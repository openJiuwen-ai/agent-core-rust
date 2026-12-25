# openjiuwen_core::duplexagent

[模块总览](../duplexagent.README.md) · [Java/JNI 语音接口](<../../OpenJiuwen Rust API (JNI) 文档.md#34-duplexvoiceruntime>) · [Java 与 Rust 源文件映射](../../../../../architecture/duplex-java-rust.csv) · [Java/JNI 会话接口](../../jni/duplexagent/session_engine.md)

通过 `crates/core/src/duplexagent.rs` 导出双工接口。会话实现位于 `crates/core/src/duplex/`，共享组件和协议实现分别位于同级的 `foundation/`、`protocol/`。目录名不改变调用方的 Rust 导入路径。

## 入口与依赖

| 使用场景 | 公开入口 | 最小 feature |
| --- | --- | --- |
| 装配本地智能体、注册匹配器、消费事件 | `DuplexReActAgent`、`base::DuplexControllerConfig`、`react::ReactRuntimeConfig`、`matcher::TaskMatcher`、`StreamFrame` | `duplex_core` |
| 自行接入模型、工具、上下文和输出 | `session::{SessionEngine, Definition, Bindings, Agent, Session}` | `duplex_core` |
| 语音输入和轮次管理 | `voice::{AudioFrame, AsrFinal, AudioFcPort}`、`openjiuwen_core::runner::voice::{VoiceTurnRuntime, VoiceAgentTurnExecutor}` | `duplex_core`，HTTP 客户端另需 `net-http` |
| MCP 调用与任务查询 | `protocol::{McpCallAdapter, McpRoute, McpCatalog}` | `duplex_local` 包含 `duplex_core` 和 `tools-mcp` |
| A2A 出站委托、入站任务和回复 | `protocol::{A2aCallAdapter, A2aIngressAdapter, A2aRpcHandler}` | `duplex_core` 与 `a2a_remote`，也可使用包含 MCP 的 `duplex_agent` |

默认的 `DuplexReActAgent` 通过会话循环处理用户输入。控制器在工具续轮、输出和保存结束后发送任务终态。自定义路由或任务执行器仍通过控制器扩展点调度。流式调用需要持续消费事件，丢弃并行流会取消该流对应的输入。结束对话时调用 `release_session` 释放会话，再用同一 ID 打开时会重新加载历史。关闭控制器使用 `agent.controller().stop().await`。

`agent_registry` 按 ID 保存 `Arc<DuplexReActAgent>`。使用 `register_duplex_react_agent`、`get_duplex_react_agent`、`list_duplex_react_agents`、`take_duplex_react_agent` 和 `remove_duplex_react_agent` 管理句柄。同 ID 注册覆盖旧记录，移除后已有的克隆仍有效。其他智能体见 [agents::agent_registry](../agents/agent_registry.md)。

## 会话契约

1. 在 Tokio 运行时中调用 `SessionEngine::start`。角色 `SA` 处理本地输入，`DA` 需要提供 `Bindings.replies`。配置为 JSON 对象，匹配器名必须存在于 `bindings.matchers`，且在 `pre`、`race` 中唯一。配置不合法时返回 `PortError`。
2. `Agent::open_session` 用租户、智能体、设备和会话 ID 定位一个实例。四项均不能为空，智能体 ID 必须与定义相同。同一作用域并发打开共享首次加载。历史有最低版本要求时在初始属性传入 `minRevision`。
3. `Session::submit` 接收非空 `input_id` 和正的剩余时间。仅 `DA` 输入需要非空 `reply_to`。同一代会话内重用输入 ID 会取得同一回执。通过 `admitted()` 观察接纳，通过 `completed()` 观察输入处理结果。`SA` 的 `COMMITTED` 表示本轮已提交，工具后续输出通过 `Output` 送达。
4. `Model::generate` 依次提交从 1 开始的帧，用 `final_answer` 结束。执行器使用 `BoundCall::report` 绑定当前调用。取消请求后，模型或工具实际停止时才释放容量。保存超时后先用 `Context::lookup` 核对未确认的部分，再按配置重试。
5. `Session::cancel` 取消指定目标，`Session::release` 关闭单个作用域。`Agent::stop("DRAIN")` 等待在途工作，默认最多 30 秒，`"CANCEL"` 立即请求关闭。重复停止共享同一回执。

`SessionEngine::start_with_diagnostics` 可选地接收代际、邮箱状态或 `TRACE` 和 JSON 事件。观察器按每个邮箱的处理顺序调用，不应阻塞或重入会话。诊断事件可能包含原始对话。默认入口 `SessionEngine::start` 不采集这些事件。`Handle::canceller` 返回与停止确认分离的取消函数，`ToolEffects` 保存 `Tools::confirm` 按顺序提交的操作。

## 本地示例

在仓库根目录下的示例项目中，创建下列 `Cargo.toml`，把 Rust 代码保存到 `src/main.rs`。在该项目中运行 `cargo run`，应打印一次 `OK`。示例使用内存上下文和本地模型，不需要远端服务。

```toml
[package]
name = "duplex-example"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
openjiuwen-core = { path = "../crates/core", default-features = false, features = ["duplex_core"] }
async-trait = "0.1"
tokio = { version = "1", features = ["macros", "rt"] }
```

```rust
use async_trait::async_trait;
use openjiuwen_core::duplexagent::session::{
    Answer, Attributes, Bindings, Definition, Frame, FrameSink, Handle, Input,
    Model, Output, PortResult, Receipt, RoundInput, Scope, SessionEngine, View,
};
use std::{sync::Arc, time::Duration};

struct Local;

impl Model for Local {
    fn generate(&self, _: RoundInput, sink: FrameSink) -> Handle {
        Handle::spawn(move |cancel| async move {
            if !cancel.is_cancelled() {
                sink.accept(Frame {
                    seq: 1,
                    final_answer: Some(Answer {
                        text: "OK".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
        })
    }
}

#[async_trait]
impl Output for Local {
    async fn send(&self, view: &View, _: u64, text: String) -> PortResult<Receipt> {
        println!("{text}");
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> PortResult<()> {
    let definition = Definition {
        agent_id: "demo".into(),
        role: "SA".into(),
        config_json: "{}".into(),
        pre: vec![],
        race: vec![],
    };
    let agent = SessionEngine::start(definition, Bindings::new(Arc::new(Local), Arc::new(Local)))?;
    let scope = Scope {
        tenant_id: "local".into(),
        agent_id: "demo".into(),
        device_id: "device".into(),
        session_id: "s1".into(),
    };
    let session = agent.open_session(scope, Attributes::new()).await?;
    let request = session.submit(Input {
        input_id: "q1".into(),
        text: "ping".into(),
        reply_to: None,
        remaining: Duration::from_secs(5),
        attributes: Attributes::new(),
    });
    let receipt = request.completed().await;
    let stopped = agent.stop("DRAIN").await;
    assert_eq!(receipt.status, "COMMITTED");
    assert_eq!(stopped.status, "APPLIED");
    Ok(())
}
```

## 远端调用

将 `McpCallAdapter` 或 `A2aCallAdapter` 作为 `Tools` 注册到 `Bindings.executors`。打开会话前可以调用 `Agent::refresh_capabilities(tenant, source)`，其中 `source` 是执行器的注册名。刷新按租户发布，重名工具会导致刷新失败。使用 `RpcTransport` 注入传输，`HttpRpcTransport` 支持 HTTP 和流式响应。对已经发出且结果未知的调用，不要在业务层直接重放。关联的任务只向原路由查询。另见 [MCP 客户端与任务](../tools/mcp/mcp.md) 和 [模型传输](../models/model.md)。

`A2aCallAdapter::execute_with_route` 为单次执行选择路由，保留当前代的连接亲和。`A2aIngressAdapter::submit_with_ack` 允许接收端返回投递失败，只有成功交付才确认回执。`McpCatalog::with_ordered_filters` 保留查询参数顺序。`RpcFrames::decode` 接收完整的 JSON 或 SSE。宿主同步 I/O 无法通过丢弃 future 停止时，`RpcTransport::requires_physical_completion` 应返回真，宿主须自行遵守剩余时间。

两种调用适配器的 `with_rpc_observer` 均可订阅请求、发送与接收阶段，回调只接收关联信息，不应阻塞。MCP 的 `pending`、`queued`、`processing`、`submitted` 表示任务仍未结束，单独出现时不触发可播报的工作进度。

## 语音

`runner::voice::VoiceTurnRuntime::new` 接收 `VoiceTurnRuntimeDeps`。宿主提供音频段存储、执行器、TTS 和打断通知，按需接入 ASR 和语音端口。调用 `start_session` 后使用 `on_audio_frame` 输入完整的 PCM16 帧，同一语音段保持采样率和声道数不变。`on_asr_final` 在 Tokio 中启动语音轮。首轮使用音频，工具续轮使用文字。`utterance_id` 应非空且在处理中保持唯一。若收到仍在处理的 ID，运行时返回错误并保留下一段音频。新语音段预拒识只丢弃当前录音。调用 `stop_session` 取消未完成的语音轮并清空缓冲，重新启动必须送入新音频。

当同一会话的上一段语音仍在处理时，内置执行器先对照已发布的历史判断新输入。若新输入被拒识，上一轮可以继续播报，噪声不会写入历史。若新输入被接受，正式会话复用首轮判断结果，提交后才执行工具。前一轮已提交的工具可以继续执行，后继轮在工具续调前最多等待 `VoiceTurnRuntimeConfig.merge_window_ms` 毫秒（默认 4000），把窗口内返回的结果一起汇总。窗口关闭后的迟到结果不会再次触发语音汇总。

## 单 Agent turn 接管与合并

通过 `SingleAgentTurnExecutor`（Java 对应 `DuplexAgentTurnRuntime`）运行，并启用会话 UA 原子性时：

1. U2 早于 A1 到达，也必须等真实 A1（含 tool_calls）持久化后才能进入模型。U1 的工具照常执行，并在 A1 提交时补登记到后继窗口。
2. U2 的工具直接执行。下一次模型调用前等待合并窗（`DuplexTurnConfig.merge_window_ms`，默认 2000 ms）；旧轮工具逐项记账，全数返回则提前关闭。真实结果与未完成调用的“执行中”占位一起进入这次模型调用，不先生成初版回答再调用一次模型补播。
3. 关窗后的迟到结果生成可继续 ReAct 的 U*。前台仍运行时，U* 保留为 `ACCEPTED`；前台结束或失败后再启动，多个后台轮串行执行。U* 沿用单 Agent 的普通 ReAct 配置和共享会话，不会因这个窗口自动改成 `BackgroundCompletionPolicy` 的执行路径，也不会自动把迭代上限改为 6。
