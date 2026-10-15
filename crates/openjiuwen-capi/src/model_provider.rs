//! Host-supplied model providers — legacy `ResourceManager::RegisterModel`
//! parity.
//!
//! The kernel already defines the extension seam: the [`ModelClientFactory`]
//! trait (provider name + create) registered via `register_factory`, looked
//! up by the `client_provider` string of a model config. Wiring a
//! C++-implemented `BaseModel` is therefore pure capi work: this module
//! implements the *kernel* trait with a client whose `invoke` forwards to a
//! host callback. Dependency direction: kernel trait ← capi implementation
//! (no inversion — the kernel knows nothing about the C ABI).
//!
//! Wire contract of the host callback (synchronous, must be callable from a
//! blocking thread):
//!
//! - request  `{"model": string, "apiKey": string, "baseUrl": string,
//!    "messages": [BaseMessage...], "tools": [ToolInfo...]?}`
//! - response `AssistantMessage` JSON (`content` / `tool_calls` /
//!   `usage_metadata` / ...) — `data = null` signals failure.
//!
//! `stream` has two shapes: providers registered through the streaming
//! entry (`openjiuwen_resource_register_model_provider_stream`, mirroring
//! the C++ `BaseModel::Invoke(content, callback)` stream callback) forward
//! every host-emitted delta as its own chunk; legacy single-shot
//! registrations degrade to one terminal chunk.

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::models::{
    register_factory, AssistantMessage, AssistantMessageChunk, BaseModelClient, BaseMessage,
    ModelClientConfig, ModelClientFactory, ModelRequestConfig,
};
use openjiuwen_core::tools::ToolInfo;

use crate::abi::{
    OpenJiuwenJsonCallFn, OpenJiuwenJsonStreamCallFn, OpenJiuwenJsonView, OpenJiuwenStringView,
};

pub(crate) fn string_from_view(view: OpenJiuwenStringView) -> Option<String> {
    if view.data.is_null() || view.size == 0 {
        return None;
    }
    Some(unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(view.data, view.size)) }
        .into_owned())
}

/// Raw host userdata marked Send for crossing into `spawn_blocking` — the
/// registration contract guarantees the binding stays valid for the process
/// lifetime, so the pointer is immutable and dereferenceable from any thread.
pub(crate) struct SendUserData(pub *mut std::ffi::c_void);
// SAFETY: see the doc comment — process-lifetime immutable binding.
unsafe impl Send for SendUserData {}

/// Call the host with a JSON request, copy the response out immediately.
pub(crate) fn call_host(
    call: OpenJiuwenJsonCallFn,
    userdata: *mut std::ffi::c_void,
    request: &serde_json::Value,
) -> Result<String, String> {
    let text = request.to_string();
    let view = OpenJiuwenJsonView {
        data: text.as_ptr(),
        size: text.len(),
    };
    // SAFETY: the registration contract (process-lifetime binding) makes the
    // callback + userdata valid; the request view only lives for this call.
    let reply = unsafe { call(userdata, view) };
    string_from_view(reply).ok_or_else(|| "host model callback failed".to_string())
}

/// Function boundary for `spawn_blocking`: forces the closure to capture the
/// whole `SendUserData` wrapper (edition-2021 precise-path capture would
/// otherwise capture the raw `*mut c_void` field and lose the Send impl —
/// same pitfall as the tool-channel pointer).
pub(crate) fn call_host_blocking(
    call: OpenJiuwenJsonCallFn,
    userdata: SendUserData,
    request: &serde_json::Value,
) -> Result<String, String> {
    call_host(call, userdata.0, request)
}

#[derive(Clone)]
struct HostModelClient {
    invoke_fn: Option<OpenJiuwenJsonCallFn>,
    stream_fn: Option<OpenJiuwenJsonStreamCallFn>,
    userdata: *mut std::ffi::c_void,
    api_key: String,
    api_base: String,
    model_config: ModelRequestConfig,
}

// SAFETY: the host contract binds the callback + userdata for the process
// lifetime (registration-time binding; the factory registry has no
// unregister path), so the raw pointer is effectively immutable and valid.
unsafe impl Send for HostModelClient {}
unsafe impl Sync for HostModelClient {}

impl HostModelClient {
    /// Shared request wire for the invoke / stream host entries.
    fn build_request(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> serde_json::Value {
        let tools = tools.map(|list| {
            list.iter()
                .map(|info| {
                    serde_json::json!({
                        "name": info.name,
                        "description": info.description,
                        "parameters": info.parameters,
                    })
                })
                .collect::<Vec<_>>()
        });
        serde_json::json!({
            "model": model,
            "apiKey": self.api_key,
            "baseUrl": self.api_base,
            "messages": messages,
            "tools": tools,
            "config": self.model_config,
        })
    }

    async fn invoke_host(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let Some(invoke_fn) = self.invoke_fn else {
            return Err(build_error(
                StatusCode::Error,
                "host model provider has no non-streaming entry",
            ));
        };
        let request = self.build_request(model, messages, tools);
        // The host callback blocks on its own model I/O — keep it off the
        // async workers (same pattern as the C tool callbacks).
        let userdata = SendUserData(self.userdata);
        let text = tokio::task::spawn_blocking(move || call_host_blocking(invoke_fn, userdata, &request))
            .await
            .map_err(|error| build_error(StatusCode::Error, format!("host call join failed: {error}")))?
            .map_err(|message| {
                build_error(StatusCode::Error, format!("host model provider failed: {message}"))
            })?;
        serde_json::from_str::<AssistantMessage>(&text).map_err(|error| {
            build_error(
                StatusCode::Error,
                format!("host model provider returned invalid response JSON: {error}"),
            )
        })
    }
}

#[async_trait]
impl BaseModelClient for HostModelClient {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.invoke_host(model, messages, tools).await
    }

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        // The stream must be 'static, so own every input instead of
        // borrowing.
        let model = model.to_string();
        let messages = messages.to_vec();
        let tools = tools.map(|list| list.to_vec());
        if let Some(stream_fn) = self.stream_fn {
            // Incremental shape: the blocking host call emits deltas through
            // a channel; its return value closes the stream.
            let request = self.build_request(&model, &messages, tools.as_deref());
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            return Box::pin(HostStream {
                launch: Some(HostStreamLaunch {
                    call: stream_fn,
                    userdata: SendUserData(self.userdata),
                    request,
                    tx,
                }),
                rx,
                saw_delta: false,
                finished: false,
            });
        }
        // Legacy single-shot registration: the host BaseModel::Invoke is one
        // blocking call — emit the whole answer as a single terminal chunk.
        let client = self.clone();
        Box::pin(OnceStream {
            future: Some(Box::pin(async move {
                client.invoke_host(&model, &messages, tools.as_deref()).await
            })),
        })
    }
}

/// One event crossing from the blocking host call to the async consumer.
enum HostStreamEvent {
    /// `PARTIAL_CONTENT` delta (code 0).
    Delta(String),
    /// The host call returned: final AssistantMessage JSON, or the failure
    /// message. Always the last event before the channel closes.
    Finished(Result<String, String>),
}

/// State owned by the blocking task for the duration of the host call; the
/// raw pointer handed to the host as `emit_userdata` is only dereferenced
/// from the synchronous `emit` callbacks, which fire before the call
/// returns.
struct HostEmitState {
    tx: tokio::sync::mpsc::UnboundedSender<HostStreamEvent>,
}

unsafe extern "C" fn host_stream_emit(
    userdata: *mut std::ffi::c_void,
    content: OpenJiuwenStringView,
    _index: i32,
    code: i32,
) {
    // SAFETY: the pointer is the `&HostEmitState` owned by the blocking task
    // currently inside the host call; emit fires synchronously on that same
    // thread, so the borrow outlives every callback.
    let state = &*(userdata as *const HostEmitState);
    // MESSAGE_END (1) carries no payload of its own — the authoritative
    // final message (tool calls / usage / finish reason) arrives through the
    // call's return value.
    if code != 0 {
        return;
    }
    if let Some(delta) = string_from_view(content) {
        // A closed receiver means the consumer is gone; the host call cannot
        // be interrupted (BaseModel::Invoke has no cancellation), so drop the
        // delta and let the call run out.
        let _ = state.tx.send(HostStreamEvent::Delta(delta));
    }
}

/// Function boundary for `spawn_blocking` (precise-path capture, see
/// `call_host_blocking`).
fn call_host_stream_blocking(
    call: OpenJiuwenJsonStreamCallFn,
    userdata: SendUserData,
    request: &serde_json::Value,
    state: &HostEmitState,
) -> Result<String, String> {
    let text = request.to_string();
    let view = OpenJiuwenJsonView {
        data: text.as_ptr(),
        size: text.len(),
    };
    // SAFETY: same process-lifetime contract as call_host; `state` outlives
    // the call because emit only fires synchronously inside it.
    let reply = unsafe {
        call(
            userdata.0,
            view,
            host_stream_emit,
            state as *const HostEmitState as *mut std::ffi::c_void,
        )
    };
    string_from_view(reply).ok_or_else(|| "host model stream callback failed".to_string())
}

/// Deferred launch parameters for the blocking host call — the stream must
/// be `'static`, so everything is owned.
struct HostStreamLaunch {
    call: OpenJiuwenJsonStreamCallFn,
    userdata: SendUserData,
    request: serde_json::Value,
    tx: tokio::sync::mpsc::UnboundedSender<HostStreamEvent>,
}

/// Incremental host stream: each `emit` delta becomes one content chunk; the
/// stream terminates with a chunk carrying the final message's tool calls /
/// usage / finish reason. Streamed text is NOT repeated on the closing chunk
/// (`AssistantMessageChunk::add` concatenates — replaying it would double
/// the answer); hosts that emit no deltas get the full content on it instead.
struct HostStream {
    /// Set until the first poll launches the blocking host call (streams are
    /// polled from async context, where the tokio runtime exists).
    launch: Option<HostStreamLaunch>,
    rx: tokio::sync::mpsc::UnboundedReceiver<HostStreamEvent>,
    saw_delta: bool,
    finished: bool,
}

impl HostStream {
    fn final_chunk(message: &AssistantMessage, saw_delta: bool) -> AssistantMessageChunk {
        AssistantMessageChunk {
            content: if saw_delta {
                None
            } else {
                Some(message.content_str())
            },
            tool_calls: message.tool_calls.clone(),
            usage_metadata: message.usage_metadata.clone(),
            finish_reason: message.finish_reason.clone(),
            ..AssistantMessageChunk::empty()
        }
    }
}

impl Stream for HostStream {
    type Item = Result<AssistantMessageChunk, BaseError>;

    fn poll_next(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if let Some(launch) = this.launch.take() {
            // First poll: hand the blocking host call to the runtime's
            // blocking pool. The task sends `Finished` and then drops the
            // sender, so the channel closes right after the final event.
            tokio::task::spawn_blocking(move || {
                let state = HostEmitState { tx: launch.tx };
                let result =
                    call_host_stream_blocking(launch.call, launch.userdata, &launch.request, &state);
                let _ = state.tx.send(HostStreamEvent::Finished(result));
            });
        }
        if this.finished {
            return std::task::Poll::Ready(None);
        }
        match this.rx.poll_recv(cx) {
            std::task::Poll::Ready(Some(HostStreamEvent::Delta(delta))) => {
                this.saw_delta = true;
                std::task::Poll::Ready(Some(Ok(AssistantMessageChunk {
                    content: Some(delta),
                    ..AssistantMessageChunk::empty()
                })))
            }
            std::task::Poll::Ready(Some(HostStreamEvent::Finished(Ok(text)))) => {
                this.finished = true;
                match serde_json::from_str::<AssistantMessage>(&text) {
                    Ok(message) => std::task::Poll::Ready(Some(Ok(Self::final_chunk(
                        &message,
                        this.saw_delta,
                    )))),
                    Err(error) => std::task::Poll::Ready(Some(Err(build_error(
                        StatusCode::Error,
                        format!("host model provider returned invalid response JSON: {error}"),
                    )))),
                }
            }
            std::task::Poll::Ready(Some(HostStreamEvent::Finished(Err(message)))) => {
                this.finished = true;
                std::task::Poll::Ready(Some(Err(build_error(
                    StatusCode::Error,
                    format!("host model provider failed: {message}"),
                ))))
            }
            std::task::Poll::Ready(None) => {
                // Channel closed without Finished (the blocking task died
                // before sending) — surface it instead of a silently empty
                // successful stream.
                this.finished = true;
                std::task::Poll::Ready(Some(Err(build_error(
                    StatusCode::Error,
                    "host model stream ended without a final message",
                ))))
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

/// One-shot stream wrapper: polls the inner future once, yields its result.
struct OnceStream {
    future:
        Option<std::pin::Pin<Box<dyn std::future::Future<Output = Result<AssistantMessage, BaseError>> + Send>>>,
}

impl Stream for OnceStream {
    type Item = Result<AssistantMessageChunk, BaseError>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let Some(future) = self.future.as_mut() else {
            return std::task::Poll::Ready(None);
        };
        match future.as_mut().poll(cx) {
            std::task::Poll::Ready(result) => {
                self.future = None;
                std::task::Poll::Ready(Some(result.map(|message| AssistantMessageChunk {
                    content: Some(message.content_str()),
                    tool_calls: message.tool_calls,
                    usage_metadata: message.usage_metadata,
                    finish_reason: message.finish_reason,
                    ..AssistantMessageChunk::empty()
                })))
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

struct HostModelFactory {
    name: String,
    invoke_fn: Option<OpenJiuwenJsonCallFn>,
    stream_fn: Option<OpenJiuwenJsonStreamCallFn>,
    userdata: *mut std::ffi::c_void,
}

// SAFETY: see HostModelClient — process-lifetime binding.
unsafe impl Send for HostModelFactory {}
unsafe impl Sync for HostModelFactory {}

impl ModelClientFactory for HostModelFactory {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError> {
        Ok(Box::new(HostModelClient {
            invoke_fn: self.invoke_fn,
            stream_fn: self.stream_fn,
            userdata: self.userdata,
            api_key: client_config.api_key,
            api_base: client_config.api_base,
            model_config,
        }))
    }
}

/// Register a host model provider under `name`. Agents reference it via the
/// `client_provider` field of their model config (exact or case-insensitive
/// match, mirroring the kernel factory lookup).
pub fn register_model_provider(
    name: &str,
    invoke_fn: OpenJiuwenJsonCallFn,
    userdata: *mut std::ffi::c_void,
) -> Result<(), String> {
    register_model_provider_stream(name, Some(invoke_fn), None, userdata)
}

/// Streaming registration (mirror of the C++ `BaseModel::Invoke(content,
/// callback)` stream callback): `stream_fn` receives the same request wire as
/// `invoke_fn`, emits incremental content through its `emit` parameter while
/// the call runs, and returns the final AssistantMessage JSON. Either entry
/// may be null — a null `stream_fn` degrades `stream()` to a single terminal
/// chunk, a null `invoke_fn` fails non-streaming calls.
pub fn register_model_provider_stream(
    name: &str,
    invoke_fn: Option<OpenJiuwenJsonCallFn>,
    stream_fn: Option<OpenJiuwenJsonStreamCallFn>,
    userdata: *mut std::ffi::c_void,
) -> Result<(), String> {
    if name.is_empty() {
        return Err("model provider name must not be empty".to_string());
    }
    if invoke_fn.is_none() && stream_fn.is_none() {
        return Err("model provider needs at least one of invoke / stream".to_string());
    }
    register_factory(Arc::new(HostModelFactory {
        name: name.to_string(),
        invoke_fn,
        stream_fn,
        userdata,
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::OpenJiuwenStreamEmitFn;

    // Matching the tests in prompt_hook.rs: a stubbed host callback can be
    // registered and looked up through the kernel factory registry.
    unsafe extern "C" fn echo_model(
        _userdata: *mut std::ffi::c_void,
        request: OpenJiuwenJsonView,
    ) -> OpenJiuwenStringView {
        let text = std::str::from_utf8(std::slice::from_raw_parts(request.data, request.size))
            .unwrap_or_default();
        let request: serde_json::Value = serde_json::from_str(text).unwrap();
        let reply = serde_json::json!({
            "content": format!("echo:{}", request["model"].as_str().unwrap_or("")),
            "role": "assistant",
        });
        thread_local! {
            static BUFFER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        BUFFER.with(|cell| {
            *cell.borrow_mut() = reply.to_string();
            let stored = cell.borrow();
            OpenJiuwenStringView {
                data: stored.as_ptr(),
                size: stored.len(),
            }
        })
    }

    #[test]
    fn host_model_provider_registers_and_serves() {
        register_model_provider("capi-host-test", echo_model, std::ptr::null_mut()).unwrap();
        let factory = openjiuwen_core::models::get_factory("capi-host-test")
            .expect("factory registered");
        assert_eq!(factory.provider_name(), "capi-host-test");
        let client = factory
            .create(
                ModelRequestConfig::default(),
                ModelClientConfig::new("capi-host-test", "key", "https://example.invalid"),
            )
            .expect("client created");
        // spawn_blocking needs a runtime — drive the invoke from one.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let reply = runtime
            .block_on(client.invoke(
                "test-model",
            &[BaseMessage {
                role: "user".to_string(),
                content: serde_json::json!("hello"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }],
            None,
        ))
        .expect("invoke succeeds");
        assert_eq!(reply.content_str(), "echo:test-model");
    }

    // 流式注册（check.md P5 回归点）：emit 吐增量、返回值给最终消息。
    // 关键断言：最终 chunk 不得重复已流出的 content（add() 是拼接语义，
    // 重复会把答案翻倍）。
    unsafe extern "C" fn stream_model(
        _userdata: *mut std::ffi::c_void,
        _request: OpenJiuwenJsonView,
        emit: OpenJiuwenStreamEmitFn,
        emit_userdata: *mut std::ffi::c_void,
    ) -> OpenJiuwenStringView {
        for part in ["Hel", "lo ", "stream"] {
            let view = OpenJiuwenStringView {
                data: part.as_ptr(),
                size: part.len(),
            };
            emit(emit_userdata, view, 0, 0); // PARTIAL_CONTENT
        }
        // MESSAGE_END：无载荷，仅示意（返回值才是权威最终消息）。
        emit(
            emit_userdata,
            OpenJiuwenStringView {
                data: std::ptr::null(),
                size: 0,
            },
            0,
            1,
        );
        thread_local! {
            static BUFFER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        let reply = serde_json::json!({
            "content": "Hello stream",
            "role": "assistant",
            "usage_metadata": {
                "input_tokens": 3,
                "output_tokens": 3,
                "total_tokens": 6,
            },
        });
        BUFFER.with(|cell| {
            *cell.borrow_mut() = reply.to_string();
            let stored = cell.borrow();
            OpenJiuwenStringView {
                data: stored.as_ptr(),
                size: stored.len(),
            }
        })
    }

    #[test]
    fn host_model_stream_forwards_deltas_without_doubling() {
        register_model_provider_stream(
            "capi-host-stream-test",
            None,
            Some(stream_model),
            std::ptr::null_mut(),
        )
        .unwrap();
        let factory = openjiuwen_core::models::get_factory("capi-host-stream-test")
            .expect("factory registered");
        let client = factory
            .create(
                ModelRequestConfig::default(),
                ModelClientConfig::new("capi-host-stream-test", "key", "https://example.invalid"),
            )
            .expect("client created");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            use futures::StreamExt;
            let mut stream = client.stream(
                "test-model",
                &[BaseMessage {
                    role: "user".to_string(),
                    content: serde_json::json!("hello"),
                    name: None,
                    tool_call_id: None,
                    tool_calls: None,
                    reasoning_content: None,
                    metadata: None,
                }],
                None,
            );
            let mut accumulated = AssistantMessageChunk::empty();
            let mut chunk_count = 0usize;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.expect("chunk ok");
                accumulated.add(&chunk);
                chunk_count += 1;
            }
            // 3 个增量 chunk + 1 个收尾 chunk（不重复 content）。
            assert_eq!(chunk_count, 4, "expected 3 deltas + 1 final chunk");
            assert_eq!(
                accumulated.content.as_deref(),
                Some("Hello stream"),
                "final chunk must not replay streamed content"
            );
            assert_eq!(
                accumulated.usage_metadata.as_ref().map(|usage| usage.total_tokens),
                Some(6),
                "usage lands on the closing chunk"
            );
        });
    }

    #[test]
    fn host_model_stream_degrades_to_single_chunk_without_stream_entry() {
        // 旧入口（无 stream 回调）注册的 provider：stream() 仍是一个终态
        // chunk——与旧行为兼容。
        register_model_provider("capi-host-once-test", echo_model, std::ptr::null_mut()).unwrap();
        let factory = openjiuwen_core::models::get_factory("capi-host-once-test")
            .expect("factory registered");
        let client = factory
            .create(
                ModelRequestConfig::default(),
                ModelClientConfig::new("capi-host-once-test", "key", "https://example.invalid"),
            )
            .expect("client created");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            use futures::StreamExt;
            let mut stream = client.stream(
                "test-model",
                &[BaseMessage {
                    role: "user".to_string(),
                    content: serde_json::json!("hello"),
                    name: None,
                    tool_call_id: None,
                    tool_calls: None,
                    reasoning_content: None,
                    metadata: None,
                }],
                None,
            );
            let mut chunks = 0usize;
            let mut accumulated = AssistantMessageChunk::empty();
            while let Some(chunk) = stream.next().await {
                accumulated.add(&chunk.expect("chunk ok"));
                chunks += 1;
            }
            assert_eq!(chunks, 1);
            assert_eq!(accumulated.content.as_deref(), Some("echo:test-model"));
        });
    }
}
