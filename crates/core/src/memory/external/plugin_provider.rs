//! 把已加载的 memory 动态插件适配成 [`MemoryProvider`]。
//!
//! 动态库的加载在 `plugin`，本适配器留在 `memory`，由记忆层调用插件层。
//!
//! # 同步 C 调用与 tokio
//!
//! C ABI 调用是同步的，插件里可能调模型（几十秒）。所以**每一次 C 调用都放进
//! `spawn_blocking`**：不占 tokio 工作线程。这也是 host 档回调的前提——
//! 插件在这些线程上回调宿主时，宿主可以安全地 `block_on` 异步模型。
//!
//! # ABI v4
//!
//! | provider 方法 | C 函数 | 插件没实现（NULL）时 |
//! |---|---|---|
//! | `configure` | `configure(config_json, services)` | 什么都不做 |
//! | `on_turn_end` | `on_turn_end(input_json)` | 什么都不做 |
//! | `flush` | `flush("{}")` | 返回空回执 |
//!
//! host 档的回调表 [`MemoryHostServices`] 由本适配器持有，生命周期 ≥ 插件实例。

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::message::BaseMessage;
use crate::plugin::{
    LoadedPlugin, MemoryHostServices, MemoryPluginRef, OpenJiuwenConfig, PluginManager,
    PluginStatus,
};
use crate::store::Embedding;

use super::provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};
use super::runtime::{FlushReport, MemoryModelSource, MemoryPurpose, MemoryRuntime, TurnInput};

/// 持有插件句柄和动态库生命周期，并缓存注册时就能读取的工具定义。
pub struct PluginMemoryProvider {
    plugin: Arc<Mutex<LoadedPlugin>>,
    name: String,
    tools: Vec<Value>,
    /// 插件实现了 v4 `configure` ⇒ 必须装配成功才算可用。
    needs_configure: bool,
    configured: AtomicBool,
    /// host 档回调表。**必须活得比插件实例长**，见 [`Drop`]。
    services: StdMutex<Option<HostServicesHolder>>,
}

impl PluginMemoryProvider {
    /// 在注册 rail 之前读取插件 schema，避免首次调用时注册错误的默认工具。
    pub async fn new(
        plugin: Arc<Mutex<LoadedPlugin>>,
        name: impl Into<String>,
    ) -> Result<Self, BaseError> {
        let (tools, needs_configure) = {
            let loaded = plugin.lock().await;
            let memory = as_memory(&loaded, StatusCode::MemoryInitError)?;
            let raw = memory
                .tool_schemas()
                .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
            let tools: Vec<Value> = serde_json::from_str(&raw).map_err(|error| {
                build_error(
                    StatusCode::MemoryInitError,
                    format!("invalid memory tool schemas: {error}"),
                )
            })?;
            (tools, memory.supports_configure())
        };
        Ok(Self {
            plugin,
            name: name.into(),
            tools,
            needs_configure,
            configured: AtomicBool::new(false),
            services: StdMutex::new(None),
        })
    }

    /// 从目录中的 `plugin.json` 与 `.openjiuwen.json` 加载 `plugins.memory` 槽。
    pub async fn from_openjiuwen_dir(root: impl AsRef<Path>) -> Result<Self, BaseError> {
        let root = root.as_ref();
        let host = OpenJiuwenConfig::from_file(root.join(".openjiuwen.json"))
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        let alias = host.plugins.get("memory").cloned().ok_or_else(|| {
            build_error(
                StatusCode::MemoryInitError,
                "`.openjiuwen.json` has no plugins.memory slot",
            )
        })?;
        let mut manager = PluginManager::from_config_files(&[root.join("plugin.json")])
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        let failures = manager.load_slots(&HashMap::from([("memory".to_string(), alias.clone())]));
        if !failures.is_empty() {
            return Err(build_error(
                StatusCode::MemoryInitError,
                format!("memory plugin load failed: {failures:?}"),
            ));
        }
        let instance = manager
            .create_plugin_instance("memory")
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        Self::new(Arc::new(Mutex::new(instance)), alias).await
    }

    /// 在阻塞线程池里拿插件、调 C 函数。
    async fn blocking<T, F>(&self, status: StatusCode, f: F) -> Result<T, BaseError>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&MemoryPluginRef<'a>) -> Result<T, BaseError> + Send + 'static,
    {
        let plugin = Arc::clone(&self.plugin);
        tokio::task::spawn_blocking(move || {
            let loaded = plugin.blocking_lock();
            let memory = as_memory(&loaded, status)?;
            f(&memory)
        })
        .await
        .map_err(|error| build_error(status, format!("memory plugin task failed: {error}")))?
    }
}

impl Drop for PluginMemoryProvider {
    fn drop(&mut self) {
        // 回调表必须比插件实例活得长。本适配器是插件的唯一持有者时，字段按声明
        // 顺序先放掉 `plugin`（插件随之 destroy），再放 `services`，顺序正确。
        // 若别处还持有插件的 Arc，插件可能在我们之后才 destroy——这时回调表不能
        // 释放，只能泄漏（一次装配一份，很小），换取不出悬垂指针。
        if Arc::strong_count(&self.plugin) > 1 {
            if let Ok(mut slot) = self.services.lock() {
                if let Some(holder) = slot.take() {
                    std::mem::forget(holder);
                }
            }
        }
    }
}

fn as_memory<'a>(
    loaded: &'a LoadedPlugin,
    status: StatusCode,
) -> Result<MemoryPluginRef<'a>, BaseError> {
    loaded
        .as_memory()
        .ok_or_else(|| build_error(status, "loaded plugin is not a memory plugin"))
}

fn ctx_json(ctx: &ProviderCallContext) -> Value {
    json!({
        "user_id": ctx.user_id,
        "scope_id": ctx.scope_id,
        "session_id": ctx.session_id,
    })
}

/// 发给插件的装配参数：可序列化的部分。host 档的模型走回调表，不进 JSON。
fn config_json(runtime: &MemoryRuntime) -> Value {
    json!({
        "data_root": runtime.data_root.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "chat": runtime.chat,
        "embed": runtime.embed,
        "config": runtime.config,
    })
}

#[async_trait]
impl MemoryProvider for PluginMemoryProvider {
    fn name(&self) -> &str {
        &self.name
    }

    /// v3 插件恒可用；v4 插件要 `configure` 成功过。
    fn is_available(&self) -> bool {
        !self.needs_configure || self.configured.load(Ordering::Acquire)
    }

    async fn initialize(&self, ctx: &ProviderCallContext) -> Result<(), BaseError> {
        let user = ctx.user_id.clone().unwrap_or_default();
        let scope = ctx.scope_id.clone().unwrap_or_default();
        let session = ctx.session_id.clone().unwrap_or_default();
        self.blocking(StatusCode::MemoryInitError, move |memory| {
            memory
                .initialize(&user, &scope, &session)
                .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))
        })
        .await
    }

    fn get_tool_schemas(&self) -> Vec<Value> {
        self.tools.clone()
    }

    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        let tool = tool_name.to_string();
        let args = Value::Object(args.clone());
        self.blocking(StatusCode::MemoryGetMemoryExecutionError, move |memory| {
            memory.handle_tool_call(&tool, &args).map_err(|error| {
                build_error(StatusCode::MemoryGetMemoryExecutionError, error.to_string())
            })
        })
        .await
    }

    async fn prefetch(&self, query: &str, _ctx: &ProviderCallContext) -> Result<String, BaseError> {
        let query = query.to_string();
        self.blocking(StatusCode::MemoryGetMemoryExecutionError, move |memory| {
            memory.prefetch(&query).map_err(|error| {
                build_error(StatusCode::MemoryGetMemoryExecutionError, error.to_string())
            })
        })
        .await
    }

    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        _ctx: &ProviderCallContext,
    ) -> Result<(), BaseError> {
        let user = user_msg.to_string();
        let assistant = assistant_msg.to_string();
        self.blocking(StatusCode::MemoryAddMemoryExecutionError, move |memory| {
            memory.sync_turn(&user, &assistant).map_err(|error| {
                build_error(StatusCode::MemoryAddMemoryExecutionError, error.to_string())
            })
        })
        .await
    }

    fn system_prompt_block(&self) -> SystemPromptBlock {
        SystemPromptBlock::Text(
            "# External Memory\nUse the registered memory tools for durable facts and preferences."
                .into(),
        )
    }

    // ───────── ABI v4 ─────────

    /// 同步方法（rail 的 `init` 是同步的）。装配只做"保存与校验"，很轻。
    fn configure(&self, runtime: &MemoryRuntime) -> Result<(), BaseError> {
        if !self.needs_configure {
            return Ok(());
        }
        if self.configured.load(Ordering::Acquire) {
            return Ok(()); // 幂等
        }
        let holder = HostServicesHolder::new(runtime);
        let services_ptr = holder.table_ptr();
        let config = config_json(runtime).to_string();

        // 注册期没有竞争；拿不到锁说明有并发调用，直接报错而不是阻塞 async 线程。
        let loaded = self.plugin.try_lock().map_err(|_| {
            build_error(StatusCode::MemoryInitError, "memory plugin is busy during configure")
        })?;
        let memory = as_memory(&loaded, StatusCode::MemoryInitError)?;
        memory
            .configure(&config, services_ptr)
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        drop(loaded);

        // 插件已经拿到了表的指针：表从此必须一直活着。
        if let Ok(mut slot) = self.services.lock() {
            *slot = Some(holder);
        }
        self.configured.store(true, Ordering::Release);
        Ok(())
    }

    async fn on_turn_end(
        &self,
        ctx: &ProviderCallContext,
        turn: &TurnInput,
    ) -> Result<(), BaseError> {
        let input = json!({ "ctx": ctx_json(ctx), "turn": turn }).to_string();
        self.blocking(StatusCode::MemoryAddMemoryExecutionError, move |memory| {
            memory.on_turn_end(&input).map(|_| ()).map_err(|error| {
                build_error(StatusCode::MemoryAddMemoryExecutionError, error.to_string())
            })
        })
        .await
    }

    async fn flush(&self) -> Result<FlushReport, BaseError> {
        self.blocking(StatusCode::MemoryAddMemoryExecutionError, move |memory| {
            let out = memory.flush().map_err(|error| {
                build_error(StatusCode::MemoryAddMemoryExecutionError, error.to_string())
            })?;
            match out.filter(|text| !text.trim().is_empty()) {
                None => Ok(FlushReport::default()),
                Some(text) => serde_json::from_str(&text).map_err(|error| {
                    build_error(
                        StatusCode::MemoryAddMemoryExecutionError,
                        format!("invalid flush report: {error}"),
                    )
                }),
            }
        })
        .await
    }
}

// ═══════════════════ host 档：插件回调宿主 ═══════════════════

/// 回调表背后的宿主状态。
struct HostServicesBox {
    models: Option<Arc<dyn MemoryModelSource>>,
    embedding: Option<Arc<dyn Embedding>>,
    /// `configure` 时捕获。没有 runtime 时回调一律返回错误。
    runtime: Option<tokio::runtime::Handle>,
}

/// 回调表与其背后的状态，一起持有、一起释放。
struct HostServicesHolder {
    _state: Box<HostServicesBox>,
    table: Box<MemoryHostServices>,
}

// 只含 Box 与 Arc；裸指针 `host_ctx` 指向自己持有的 `_state`。
unsafe impl Send for HostServicesHolder {}

impl HostServicesHolder {
    fn new(runtime: &MemoryRuntime) -> Self {
        let state = Box::new(HostServicesBox {
            models: runtime.host_models.clone(),
            embedding: runtime.host_embedding.clone(),
            runtime: tokio::runtime::Handle::try_current().ok(),
        });
        let host_ctx = &*state as *const HostServicesBox as *mut c_void;
        let table = Box::new(MemoryHostServices {
            host_ctx,
            complete: runtime.host_models.as_ref().map(|_| host_complete as _),
            embed: runtime.host_embedding.as_ref().map(|_| host_embed as _),
            free_string: host_free_string,
        });
        Self { _state: state, table }
    }

    fn table_ptr(&self) -> *const MemoryHostServices {
        &*self.table as *const MemoryHostServices
    }
}

fn write_out(out: *mut *mut c_char, value: &Value) -> c_int {
    if out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    match CString::new(value.to_string()) {
        Ok(text) => {
            unsafe { *out = text.into_raw() };
            PluginStatus::Ok as c_int
        }
        Err(_) => PluginStatus::InternalError as c_int,
    }
}

fn read_request(request_json: *const c_char) -> Option<Value> {
    if request_json.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(request_json) }.to_str().ok()?;
    serde_json::from_str(text).ok()
}

/// 在宿主 runtime 上同步跑一个 future。
///
/// `Handle::block_on` 在 tokio 工作线程上会 panic——那说明调用方违反了线程约束。
/// 这里把 panic 接住转成错误：一个违规调用不该把整个进程带崩。
fn run_on_host<F: std::future::Future>(host: &HostServicesBox, future: F) -> Option<F::Output> {
    let handle = host.runtime.as_ref()?;
    match catch_unwind(AssertUnwindSafe(|| handle.block_on(future))) {
        Ok(output) => Some(output),
        Err(_) => {
            log::error!(
                "[MEMORY_HOST_SERVICE_WRONG_THREAD] a memory plugin called back the host on a \
                 tokio worker thread; call it from a blocking or plugin-owned thread"
            );
            None
        }
    }
}

extern "C" fn host_complete(
    host_ctx: *mut c_void,
    request_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if host_ctx.is_null() {
            return PluginStatus::InvalidArgument as c_int;
        }
        let host = unsafe { &*(host_ctx as *const HostServicesBox) };
        let Some(request) = read_request(request_json) else {
            return PluginStatus::InvalidArgument as c_int;
        };
        let Some(models) = host.models.as_ref() else {
            return PluginStatus::NotImplemented as c_int;
        };
        let purpose: MemoryPurpose = match serde_json::from_value(request["purpose"].clone()) {
            Ok(purpose) => purpose,
            Err(_) => return PluginStatus::InvalidArgument as c_int,
        };
        // 这个用途宿主不给模型：插件据此跳过那一步，不是错误。
        let Some((model, model_name)) = models.model_for(purpose) else {
            return PluginStatus::NotImplemented as c_int;
        };
        let messages: Vec<BaseMessage> = request["messages"]
            .as_array()
            .map(|items| items.iter().map(to_base_message).collect())
            .unwrap_or_default();
        let Some(reply) = run_on_host(host, model.invoke(&model_name, &messages, None)) else {
            return PluginStatus::InternalError as c_int;
        };
        match reply {
            Ok(message) => write_out(out, &json!({ "text": message.content_str() })),
            Err(error) => {
                log::warn!(
                    "[MEMORY_HOST_COMPLETE_FAILED] purpose={} error={}",
                    purpose.as_str(),
                    error.message()
                );
                PluginStatus::InternalError as c_int
            }
        }
    }));
    result.unwrap_or(PluginStatus::InternalError as c_int)
}

extern "C" fn host_embed(
    host_ctx: *mut c_void,
    request_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if host_ctx.is_null() {
            return PluginStatus::InvalidArgument as c_int;
        }
        let host = unsafe { &*(host_ctx as *const HostServicesBox) };
        let Some(request) = read_request(request_json) else {
            return PluginStatus::InvalidArgument as c_int;
        };
        let Some(embedding) = host.embedding.as_ref() else {
            return PluginStatus::NotImplemented as c_int;
        };
        let texts: Vec<String> = request["texts"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| item.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let Some(vectors) = run_on_host(host, embedding.embed_documents(&texts, None)) else {
            return PluginStatus::InternalError as c_int;
        };
        match vectors {
            Ok(vectors) => write_out(
                out,
                &json!({ "vectors": vectors, "dimension": embedding.dimension() }),
            ),
            Err(error) => {
                log::warn!("[MEMORY_HOST_EMBED_FAILED] error={}", error.message());
                PluginStatus::InternalError as c_int
            }
        }
    }));
    result.unwrap_or(PluginStatus::InternalError as c_int)
}

extern "C" fn host_free_string(s: *mut c_char) {
    if !s.is_null() {
        unsafe {
            let _ = CString::from_raw(s);
        }
    }
}

fn to_base_message(value: &Value) -> BaseMessage {
    BaseMessage {
        role: value["role"].as_str().unwrap_or("user").to_string(),
        content: Value::String(value["content"].as_str().unwrap_or_default().to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::AssistantMessage;
    use crate::models::model_clients::client::BaseModelClient;
    use crate::models::{Model, ModelClientConfig};
    use crate::models::chunk::AssistantMessageChunk;
    use crate::tools::tool_info::ToolInfo;
    use crate::memory::external::SingleModelSource;
    use futures::Stream;
    use std::pin::Pin;

    /// 把收到的最后一条消息原样回显，并记下被调了几次。
    struct EchoClient {
        calls: Arc<StdMutex<Vec<String>>>,
    }

    #[async_trait]
    impl BaseModelClient for EchoClient {
        async fn invoke(
            &self,
            _model: &str,
            messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            let last = messages.last().map(BaseMessage::content_str).unwrap_or_default();
            self.calls.lock().unwrap().push(last.clone());
            Ok(AssistantMessage::new(&format!("echo:{last}")))
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn echo_runtime() -> (MemoryRuntime, Arc<StdMutex<Vec<String>>>) {
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let model = Model::with_client(
            Box::new(EchoClient { calls: calls.clone() }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let runtime = MemoryRuntime {
            host_models: Some(Arc::new(SingleModelSource {
                model: Arc::new(model),
                model_name: "stub".into(),
            })),
            ..Default::default()
        };
        (runtime, calls)
    }

    /// 像插件那样调回调表：调 complete、读 out、用表里的 free_string 释放。
    fn call_complete(table: *const MemoryHostServices, request: &str) -> (c_int, Option<String>) {
        let table = unsafe { &*table };
        let complete = table.complete.expect("complete present");
        let request = CString::new(request).unwrap();
        let mut out: *mut c_char = std::ptr::null_mut();
        let status = complete(table.host_ctx, request.as_ptr(), &mut out);
        let text = (!out.is_null()).then(|| {
            let text = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_string();
            (table.free_string)(out);
            text
        });
        (status, text)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn host_complete_runs_the_host_model_from_a_blocking_thread() {
        let (runtime, calls) = echo_runtime();
        let holder = HostServicesHolder::new(&runtime);
        let table = holder.table_ptr() as usize;
        let (status, text) = tokio::task::spawn_blocking(move || {
            call_complete(
                table as *const MemoryHostServices,
                r#"{"purpose":"extract","messages":[{"role":"user","content":"我偏好 Rust"}]}"#,
            )
        })
        .await
        .unwrap();
        assert_eq!(status, PluginStatus::Ok as c_int);
        let text: Value = serde_json::from_str(&text.unwrap()).unwrap();
        assert_eq!(text["text"], "echo:我偏好 Rust");
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn host_complete_on_a_worker_thread_returns_an_error_instead_of_panicking() {
        let (runtime, calls) = echo_runtime();
        let holder = HostServicesHolder::new(&runtime);
        // 直接在 tokio 工作线程上调：违反线程约束。
        let (status, text) = call_complete(
            holder.table_ptr(),
            r#"{"purpose":"rerank","messages":[{"role":"user","content":"x"}]}"#,
        );
        assert_eq!(status, PluginStatus::InternalError as c_int);
        assert!(text.is_none());
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn missing_host_models_leaves_complete_null() {
        let holder = HostServicesHolder::new(&MemoryRuntime::default());
        let table = unsafe { &*holder.table_ptr() };
        assert!(table.complete.is_none());
        assert!(table.embed.is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bad_purpose_is_an_invalid_argument() {
        let (runtime, _) = echo_runtime();
        let holder = HostServicesHolder::new(&runtime);
        let table = holder.table_ptr() as usize;
        let (status, _) = tokio::task::spawn_blocking(move || {
            call_complete(table as *const MemoryHostServices, r#"{"purpose":"nope","messages":[]}"#)
        })
        .await
        .unwrap();
        assert_eq!(status, PluginStatus::InvalidArgument as c_int);
    }

    #[test]
    fn config_json_carries_root_and_endpoints_but_not_host_models() {
        let (mut runtime, _) = echo_runtime();
        runtime.data_root = Some("/tmp/u1".into());
        let value = config_json(&runtime);
        assert_eq!(value["data_root"], "/tmp/u1");
        assert!(value.get("host_models").is_none());
        assert!(value["chat"].is_null());
    }
}
