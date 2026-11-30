//! 跨 .so 双 tokio 桥：把模型客户端的调用“钉扎”回引擎归属的运行时。
//!
//! # 背景（为什么需要这层代理）
//!
//! `memory-core-rust` 与 `agent-core-rust` 两个 AAR 各自静态链接一份
//! openjiuwen-core，也就各自内嵌一份 tokio。tokio 的“当前运行时”上下文存放在
//! tokio 自身的 thread-local 里——两份 .so 的 TLS **互不可见**：core AAR 的
//! runtime 在自己线程上进入的上下文，对 memory AAR 内嵌的那份 tokio 来说
//! 是空的。
//!
//! 跨 .so Arc 桥把引擎交给 core AAR 的 ReAct 记忆 rail 后，rail 会用自己的
//! runtime poll 引擎的异步方法。引擎内部的网络调用（reqwest → tokio time /
//! spawn）走的是 memory AAR 的 tokio 副本，在其上查不到任何运行时上下文，
//! 于是 `Handle::current` 直接 panic——且该 panic 跨 .so 传播时属于
//! foreign exception，任何 `catch_unwind` 都接不住，进程直接 abort。
//!
//! # 解法
//!
//! 引擎创建时（正处于 memory AAR 自己的 `block_on` 上下文内）把模型客户端
//! 包成本代理：每次异步调用先 `Runtime::spawn` 回**归属运行时**（`spawn` 基于
//! 句柄而非 thread-local，任意线程可调），调用方拿到 `JoinHandle` 再 await——
//! `JoinHandle` 的 poll 不依赖任何运行时上下文，可被任意 runtime 安全等待。
//! 由此引擎的行为与在归属运行时上直接调用完全一致，仅多一次调度跳；
//! 归属侧任务 panic 时以 `JoinError` 归一为 `BaseError`，不再跨 .so 裸抛。
//!
//! 流式接口无法整体搬移（poll 发生在调用方线程），改为 mpsc 泵：归属侧任务
//! 拉取真实流并推入 channel，调用方持有 `mpsc::Receiver`（其 poll_recv 同样
//! 不依赖运行时上下文）。

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::generation::{
    AudioGenerationResponse, ImageGenerationResponse, VideoGenerationResponse,
};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_request_config::ModelRequestConfig;
use crate::tools::tool_info::ToolInfo;

use super::client::BaseModelClient;

/// JoinError 归一：归属侧任务 panic / 被取消都按模型调用失败上报，
/// 不让 panic 跨 .so 传播成 foreign exception。
fn join_error(error: tokio::task::JoinError) -> BaseError {
    build_error(
        StatusCode::ModelCallFailed,
        format!("pinned model client task failed: {error}"),
    )
}

/// [`BaseModelClient`] 的归属运行时钉扎代理（见模块文档）。
pub struct RuntimePinnedModelClient {
    /// 真实客户端。Arc 以便每次调用都能把引用移入归属运行时的任务。
    inner: Arc<dyn BaseModelClient>,
    /// 归属运行时句柄；`spawn` 基于句柄派发，不依赖当前线程的 tokio 上下文。
    handle: Handle,
}

impl RuntimePinnedModelClient {
    /// 以当前线程所处的 tokio 运行时为归属运行时包装 `client`。
    ///
    /// 必须在归属运行时的上下文内调用（典型即引擎创建时的 `block_on` 中），
    /// 否则返回配置错误——宁可显式失败，也不静默钉到一个空句柄。
    pub fn new(client: Box<dyn BaseModelClient>) -> Result<Self, BaseError> {
        let handle = Handle::try_current().map_err(|_| {
            build_error(
                StatusCode::ConfigError,
                "runtime-pinned client must be created inside its home tokio runtime",
            )
        })?;
        Ok(Self {
            inner: Arc::from(client),
            handle,
        })
    }
}

#[async_trait]
impl BaseModelClient for RuntimePinnedModelClient {
    // 诊断开关是包裹后的一次性状态变更，而真实客户端已移入 Arc 共享；
    // 钉扎场景（跨 .so 记忆引擎）不消费该开关，保持 no-op。
    fn enable_runtime_diagnostics(&mut self) {}

    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let model = model.to_owned();
        let messages = messages.to_vec();
        let tools = tools.map(|tools| tools.to_vec());
        handle
            .spawn(async move {
                inner.invoke(&model, &messages, tools.as_deref()).await
            })
            .await
            .map_err(join_error)?
    }

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        // mpsc 泵：真实流在归属运行时上被拉取并推入 channel；接收端的
        // poll_recv 不依赖运行时上下文，可被任意线程安全消费。
        let (sender, receiver) = mpsc::channel::<Result<AssistantMessageChunk, BaseError>>(32);
        let inner = Arc::clone(&self.inner);
        let model = model.to_owned();
        let messages = messages.to_vec();
        let tools = tools.map(|tools| tools.to_vec());
        self.handle.spawn(async move {
            let mut stream = inner.stream(&model, &messages, tools.as_deref());
            while let Some(chunk) = stream.next().await {
                // 接收端已放弃（下游 drop）即停止拉取，不空转归属运行时。
                if sender.send(chunk).await.is_err() {
                    break;
                }
            }
        });
        Box::pin(PinnedChunkStream { receiver })
    }

    async fn invoke_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Result<AssistantMessage, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let model = model.to_owned();
        let messages = messages.to_vec();
        let tools = tools.map(|tools| tools.to_vec());
        let override_config = override_config.cloned();
        handle
            .spawn(async move {
                inner
                    .invoke_with_config(
                        &model,
                        &messages,
                        tools.as_deref(),
                        override_config.as_ref(),
                    )
                    .await
            })
            .await
            .map_err(join_error)?
    }

    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let (sender, receiver) = mpsc::channel::<Result<AssistantMessageChunk, BaseError>>(32);
        let inner = Arc::clone(&self.inner);
        let model = model.to_owned();
        let messages = messages.to_vec();
        let tools = tools.map(|tools| tools.to_vec());
        let override_config = override_config.cloned();
        self.handle.spawn(async move {
            let mut stream =
                inner.stream_with_config(&model, &messages, tools.as_deref(), override_config.as_ref());
            while let Some(chunk) = stream.next().await {
                if sender.send(chunk).await.is_err() {
                    break;
                }
            }
        });
        Box::pin(PinnedChunkStream { receiver })
    }

    async fn generate_image(
        &self,
        model: &str,
        messages: &[BaseMessage],
        size: &str,
        negative_prompt: &str,
        n: u32,
        prompt_extend: bool,
        watermark: bool,
        seed: u32,
    ) -> Result<ImageGenerationResponse, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let model = model.to_owned();
        let messages = messages.to_vec();
        let size = size.to_owned();
        let negative_prompt = negative_prompt.to_owned();
        handle
            .spawn(async move {
                inner
                    .generate_image(
                        &model,
                        &messages,
                        &size,
                        &negative_prompt,
                        n,
                        prompt_extend,
                        watermark,
                        seed,
                    )
                    .await
            })
            .await
            .map_err(join_error)?
    }

    async fn generate_speech(
        &self,
        model: &str,
        messages: &[BaseMessage],
        voice: &str,
        language_type: &str,
    ) -> Result<AudioGenerationResponse, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let model = model.to_owned();
        let messages = messages.to_vec();
        let voice = voice.to_owned();
        let language_type = language_type.to_owned();
        handle
            .spawn(async move {
                inner.generate_speech(&model, &messages, &voice, &language_type).await
            })
            .await
            .map_err(join_error)?
    }

    async fn generate_video(
        &self,
        model: &str,
        messages: &[BaseMessage],
        img_url: &str,
        audio_url: &str,
        size: &str,
        resolution: &str,
        duration: u32,
        prompt_extend: bool,
        watermark: bool,
        negative_prompt: &str,
        seed: Option<u32>,
    ) -> Result<VideoGenerationResponse, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let model = model.to_owned();
        let messages = messages.to_vec();
        let img_url = img_url.to_owned();
        let audio_url = audio_url.to_owned();
        let size = size.to_owned();
        let resolution = resolution.to_owned();
        let negative_prompt = negative_prompt.to_owned();
        handle
            .spawn(async move {
                inner
                    .generate_video(
                        &model,
                        &messages,
                        &img_url,
                        &audio_url,
                        &size,
                        &resolution,
                        duration,
                        prompt_extend,
                        watermark,
                        &negative_prompt,
                        seed,
                    )
                    .await
            })
            .await
            .map_err(join_error)?
    }

    fn supports_kv_cache_release(&self) -> bool {
        self.inner.supports_kv_cache_release()
    }
}

/// mpsc 接收端适配为 `futures::Stream`；`poll_recv` 不依赖运行时上下文。
struct PinnedChunkStream {
    receiver: mpsc::Receiver<Result<AssistantMessageChunk, BaseError>>,
}

impl Stream for PinnedChunkStream {
    type Item = Result<AssistantMessageChunk, BaseError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.receiver.poll_recv(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;

    /// 构造一条 user 消息（BaseMessage 无 new 构造器，走 serde 形态）。
    fn user_message(content: &str) -> BaseMessage {
        serde_json::from_value(serde_json::json!({"role": "user", "content": content}))
            .expect("valid BaseMessage")
    }

    /// 记录每次调用发生的线程并返回固定应答的假客户端。
    struct SharedCalls {
        calls: Arc<std::sync::Mutex<Vec<std::thread::ThreadId>>>,
    }

    #[async_trait]
    impl BaseModelClient for SharedCalls {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            self.calls.lock().unwrap().push(std::thread::current().id());
            Ok(AssistantMessage::new("from-home-runtime"))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            let first = serde_json::from_value(serde_json::json!({"content": "chunk-1"})).unwrap();
            let second = serde_json::from_value(serde_json::json!({"content": "chunk-2"})).unwrap();
            Box::pin(futures::stream::iter(vec![Ok(first), Ok(second)]))
        }
    }

    #[test]
    fn pinned_client_rejects_creation_outside_any_runtime() {
        let error = RuntimePinnedModelClient::new(Box::new(SharedCalls {
            calls: Arc::new(std::sync::Mutex::new(Vec::new())),
        }))
        .err()
        .expect("must refuse to pin without a home runtime");
        assert!(error.message().contains("home tokio runtime"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pinned_invoke_and_stream_work_from_a_foreign_runtime() {
        // 在归属运行时上下文中创建钉扎客户端。
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let pinned = Arc::new(
            RuntimePinnedModelClient::new(Box::new(SharedCalls {
                calls: Arc::clone(&calls),
            }))
            .unwrap(),
        );

        // 在另一条线程上用一个**不同的** current-thread runtime 驱动调用：
        // 归属上下文对那一线程不可见，只有基于句柄的 spawn 才能正确路由。
        let result = std::thread::spawn(move || {
            let foreign = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            foreign.block_on(async {
                let caller = std::thread::current().id();
                let message = pinned
                    .invoke("m", &[user_message("hi")], None)
                    .await
                    .unwrap();
                let chunks: Vec<String> = pinned
                    .stream("m", &[user_message("hi")], None)
                    .filter_map(|chunk| async move { chunk.ok().and_then(|c| c.content) })
                    .collect()
                    .await;
                (caller, message, chunks)
            })
        })
        .join()
        .expect("foreign thread must not panic");

        let (caller, message, chunks) = result;
        assert_eq!(message.content, serde_json::json!("from-home-runtime"));
        assert_eq!(chunks, vec!["chunk-1", "chunk-2"]);
        // 调用必须发生在归属运行时的工作线程，而非发起线程。
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert_ne!(
            recorded[0], caller,
            "invoke must be routed to the home runtime"
        );
    }
}
