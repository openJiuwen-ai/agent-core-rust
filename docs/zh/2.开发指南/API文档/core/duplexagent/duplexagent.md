# openjiuwen_core::duplexagent

[模块总览](../duplexagent.README.md) · [Java/JNI 语音接口](<../../OpenJiuwen Rust API (JNI) 文档.md#34-duplexvoiceruntime>) · [Java 与 Rust 源文件映射](../../../../../architecture/duplex-java-rust.csv) · [Java/JNI 会话接口](../../jni/duplexagent/session_engine.md)

双工接口由 `crates/core/src/duplex_agent.rs` 导出。会话实现位于 `duplex_agent/duplex/`，协议适配器位于 `duplex_agent/protocol/`。Java `foundation` 对应的共享组件按职责分布在 `common/`、`models/`、`context/`、`controller/` 和 `agent_base/`。调用方使用下文列出的公开 Rust 路径。

`duplex_agent/duplex/agent/` 装配智能体，`duplex/voice/` 提供音频端口，`duplex/host/` 管理设备端的前台接管、拒识恢复和补充答复。使用同一智能体和会话 ID 的文本和语音共享已经提交的历史。

## 入口与依赖

| 使用场景 | 公开入口 | 最小 feature |
| --- | --- | --- |
| 创建本地智能体，读取文本增量和终态 | `DuplexReActAgent`、`react::ReactRuntimeConfig`、`DuplexStream`、`StreamFrame` | `duplex_core` |
| 提交和取消轮次，监听接管与合并事件 | `turns::{DuplexTurnRegistry, DuplexTurnStartRequest, SingleAgentTurnExecutor}` | `duplex_core` |
| 自行接入模型、工具、上下文和输出 | `DuplexReActAgent::for_sessions`, `SessionOutput`, `session::{SessionEngine, Definition, Bindings, Agent, Session}` | `duplex_core` |
| 语音输入和轮次管理 | `voice::{AudioFrame, AsrFinal, AudioFcPort}`、`voice::{VoiceTurnRuntime, VoiceAgentTurnExecutor}` | `duplex_core`，HTTP 客户端另需 `net-http` |
| MCP 调用与任务查询 | `protocol::{McpCallAdapter, McpRoute, McpCatalog}` | `duplex_local` 包含 `duplex_core` 和 `tools-mcp` |
| A2A 出站委托、入站任务和回复 | `protocol::{RemoteAgent, RemoteCall, RemoteMessage, RemoteResult, A2aCallAdapter, A2aIngressAdapter, A2aRpcHandler}` | `duplex_core` 与 `a2a_remote`，也可使用包含 MCP 的 `duplex_agent` |

在 Tokio 运行时中调用 `DuplexReActAgent::new(card, config).await`，成功时返回 `Arc<DuplexReActAgent>`。`ReactRuntimeConfig::new(react, prompt)` 要求 `react.model_client_config` 已配置。使用内置 OpenAI 客户端时还需启用 `models-openai`。模型请求默认非流式，可用 `with_streaming(true)` 开启。通过 `Runner` 按智能体 ID 注册工具后，调用 `add_tool_shared(card).await`，新工具从下一次提交生效。

- `invoke_controller(inputs, &session)` 收集一次回答。文本输入需要非空字符串 `query`。参数和启动错误通过 `Result` 返回，模型执行失败也可能表现为 `task_failed` 终态。
- `stream_via_controller(inputs, &session, modes)` 返回 `DuplexStream`。循环调用 `next_frame().await`，依次处理 `StreamFrame::Raw` 增量和 `StreamFrame::Chunk` 终态，直到返回 `None`。省略模式、传入空列表或包含 `Output` 时才推送文本增量。提前丢弃流会取消该输入。
- 宿主持有并共享返回的 `Arc`。`release_session(id).await` 清空该 ID 的活动输入和历史，复用 ID 会创建新会话。最后调用 `stop().await` 停止引擎。模型、工具和输出的自定义实现可直接注入 `session::Bindings`。

### 跨实例恢复历史

`ReactRuntimeConfig::with_session_checkpoint(true)` 开启本地双工检查点，默认关闭。首次打开会话时绑定 `Session::checkpointer()`。默认内存后端支持进程内重建实例，启用 `store-sqlite` 并在启动时配置同一个 SQLite 文件后可跨进程恢复。自定义后端须保留消息的元数据，显式禁用检查点的 Session 无法启用恢复。

- 同一租户、智能体、设备和会话共享一份双工历史。本地租户和设备均为 `local`，多用户应用应分配彼此隔离的会话 ID。普通 ReAct 历史使用独立的键。
- 等待终态后调用 `stop().await`，再用相同的卡片 ID、会话 ID 和存储打开新实例。一个进程内同一存储句柄的同一作用域只允许一个写入实例。跨进程交接须先停止旧写入者。
- 恢复已提交的文本、语音、打断标记和已配对的工具结果。拒识音频不会写入历史，在途推理和工具不会重新执行。损坏的检查点导致打开失败，未找到记录则开始新对话。
- 要删除历史，调用 `try_release_session(id).await` 并检查返回结果。空白 ID、写入权冲突或删除失败返回错误。`release_session` 记录错误日志。使用自定义后端时，应在停止绑定该后端的实例前清除历史。

## 通过 BaseAgent、Runner 和 A2A Server 调用

`DuplexReActAgent` 实现 [`BaseAgent`](../agents/agent.md)。`agent_factory()` 返回 `agents::AgentFactory`。每次调用工厂都得到一个新的 `Box<dyn BaseAgent>`，各句柄共享原有 `SessionEngine`。同一会话可以在前一轮结束前继续提交输入，抢占时机由引擎策略决定。

- **注册和配置**。先用 `Arc::make_mut(&mut agent)` 配置 `ability_manager_mut()`、`prompt_builder_mut()`、`register_callback` 或 `register_rail`，再创建工厂。工厂保留配置快照，之后对单个句柄的修改只作用于该句柄。`add_tool_shared` 注册的宿主工具从下一轮起对所有句柄可见。本地工具实例优先，全局查找仍校验 Agent 标签。`configure` 可修改 `system_prompt`，更换模型、流式模式或轮次上限需要新建实例。`get_config` 不返回模型凭据。
- **调用和会话**。`invoke` 和 `stream` 接受字符串或含非空 `query` 的对象。直接调用时优先采用显式 Session，缺省时采用 `conversation_id`，再缺省时生成新 ID。[Runner](../runner/runner.md) 省略 Session 时会创建新会话。若需延续历史，请每次传入具有相同 ID 的 Session。不同用户或租户应使用隔离的会话 ID。
- **结果和取消**。`invoke` 返回含 `result_type` 和 `output` 的结果，执行失败返回 `Err`。`stream` 转发 `llm_output` 和工具进度，最后发送一次 `answer`、`cancelled` 或 `error`。增量文本已发出时，`answer` 不重复携带正文。工具进度不能占用模型增量和上述终态类型。提前丢弃流只取消对应输入。`release_session` 释放指定会话，`stop` 会停止所有共享句柄的引擎。
- **回调**。标准调用触发调用、模型、工具和完成事件。Rail 可提供模型响应或工具结果。卸载时先释放共享同一 Rail 的工厂和句柄，按注册前的对象地址调用 `unregister_rail_by_key`。排空失败或仍有共享引用时返回错误。成功后恢复原工具和提示词。
- **A2A**。启用 `a2a_server` 后，将同一 ID 传给 [`RustA2aExecutor::new`](../a2a/a2a.md) 即可使用已注册的工厂。`contextId` 控制会话历史，`taskId` 标识取消目标。需要 `reply_to` 的委派走 `A2aIngressAdapter`，语音和轮次接管继续使用 `voice` 和 `turns`。

下面的片段接收已在 Tokio 中构造好的独占示例实例，依赖 `openjiuwen-core` 的 `duplex_core`、已配置的模型提供方和 `serde_json`。示例结束时注销并停止该实例。长期运行的服务应在所有请求结束后再执行清理。

```rust
use openjiuwen_core::{
    agents::AgentFactory,
    common::TagMatchStrategy,
    duplexagent::DuplexReActAgent,
    runner::{AgentRef, Runner},
    session::create_agent_session,
};
use serde_json::json;

async fn run_once(agent: &DuplexReActAgent) {
    let id = agent.card().id();
    let factory: AgentFactory = agent.agent_factory();
    let resources = Runner::resource_mgr();
    resources.write().await.add_agent(agent.card().clone(), factory, "local");
    let session = create_agent_session(Some("conversation-1"), Some(id));
    let result = Runner::run_agent(
        AgentRef::Id(id.to_owned()), json!({"query":"Hello"}), Some(session),
    ).await;
    if let Some(reply) = result.get_value() {
        println!("{reply}");
    } else {
        eprintln!("{:?}", result.get_error());
    }
    resources.write().await.remove_agent(
        id, &["local".to_owned()], TagMatchStrategy::All, false,
    ).expect("registered agent");
    agent.release_session("conversation-1").await;
    agent.stop().await;
}
```

## 持续会话与输出端点

SDK 使用 `DuplexReActAgent::for_sessions(definition, bindings)` 创建长期实例。先调用 `refresh_capabilities`，再调用 `open_session(scope, context)`。每条输入只调用 `session.submit(input)`。U2 可以在 U1 工具返回前提交。`reload_definition` 更新后续会话使用的定义，`stop_sessions("DRAIN")` 可以等待工作收尾。自定义绑定的实例从端口接收输入输出，`invoke_controller` 等本地入口需要本地构造函数。

`SessionOutput::new(lookup)` 由宿主按作用域、代次和 `view.environment["inputId"]` 查找 `Arc<Endpoint>`。工具轮的 `origin_id` 标识批次。`Endpoint::new(observer)` 将逐段文本、封口和结束分别交给 `SessionObserver::on_segment`、`on_sealed` 和 `on_end`。跳号或交付失败时 `on_failure` 接收错误，重复片段和重复封口会被忽略。端点已经解绑时返回 `CLOSED`。

默认 `ReceiptBoundary::Commit` 在 U 提交后发布 `completed()`，端点仍可收到 T。`for_sessions_with_options(definition, bindings, ReceiptBoundary::AfterFollowUps, None)` 会等到关联工具、输出和写入收尾。本地调用用它回收绑定。已提交的请求在工作收尾前被取消时返回 `CANCELLED`，会话提前关闭时返回 `FAILED`。DA 使用委派终态。两种等待方式都通过 `Output` 交付正常回答。

## 会话契约

1. 在 Tokio 运行时中调用 `DuplexReActAgent::for_sessions`。角色 `SA` 处理本地输入，`DA` 需要提供 `Bindings.replies`。配置为 JSON 对象，匹配器名必须存在于 `bindings.matchers`，且在 `pre`、`race` 中唯一。配置不合法时返回 `PortError`。
2. `DuplexReActAgent::open_session` 用租户、智能体、设备和会话 ID 定位一个实例。四项均不能为空，智能体 ID 必须与定义相同。同一作用域并发打开共享首次加载。历史有最低版本要求时在初始属性传入 `minRevision`。
3. `Session::submit` 接收非空 `input_id` 和正的剩余时间。仅 `DA` 输入需要非空 `reply_to`。同一代会话内重用输入 ID 会取得同一回执。通过 `admitted()` 观察接纳，通过 `completed()` 观察输入处理结果。`SA` 的 `COMMITTED` 表示本轮已提交，工具后续输出通过 `Output` 送达。
4. `Model::generate` 依次提交从 1 开始的帧，用 `final_answer` 结束。执行器使用 `BoundCall::report` 绑定当前调用。取消请求后，模型或工具实际停止时才释放容量。保存超时后先用 `Context::lookup` 核对未确认的部分，再按配置重试。
5. `Session::cancel` 取消指定目标，`Session::release` 关闭单个作用域。`DuplexReActAgent::stop_sessions("DRAIN")` 等待在途工作，默认最多 30 秒，`"CANCEL"` 立即请求关闭。重复停止共享同一回执。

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
use openjiuwen_core::duplexagent::DuplexReActAgent;
use openjiuwen_core::duplexagent::session::{
    Answer, Attributes, Bindings, Definition, Frame, FrameSink, Handle, Input,
Model, Output, PortResult, Receipt, RoundInput, Scope, View,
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
let agent = DuplexReActAgent::for_sessions(definition, Bindings::new(Arc::new(Local), Arc::new(Local)))?;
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
let stopped = agent.stop_sessions("DRAIN").await;
    assert_eq!(receipt.status, "COMMITTED");
    assert_eq!(stopped.status, "APPLIED");
    Ok(())
}
```

## 远端调用

使用 `protocol::RemoteAgent::new(transport)` 持有按会话作用域隔离的 A2A 客户端。`invoke(call, message).await` 发送 `SendMessage`，`stream(call, message, receiver)` 交付业务进度和终态。`stream_with_async_route` 在等待宿主路由期间固定客户端。调用 `A2aCallAdapter::with_remote_agent` 复用同一代理时，工具通路只选择首个业务进度并保留任务控制事实。取消后等待 `Handle::stopped`，关闭作用域时调用 `release`。这里的 `RemoteAgent` 属于双工协议包，Runner 的远端代理 API 保持原样。

将 `McpCallAdapter` 或 `A2aCallAdapter` 作为 `Tools` 注册到 `Bindings.executors`。打开会话前可以调用 `Agent::refresh_capabilities(tenant, source)`，其中 `source` 是执行器的注册名。刷新按租户发布，重名工具会导致刷新失败。使用 `RpcTransport` 注入传输，`HttpRpcTransport` 支持 HTTP 和流式响应。对已经发出且结果未知的调用，不要在业务层直接重放。关联的任务只向原路由查询。另见 [MCP 客户端与任务](../tools/mcp/mcp.md) 和 [模型传输](../models/model.md)。

`A2aCallAdapter::execute_with_route` 为单次执行选择路由，保留当前代的连接亲和。`A2aIngressAdapter::submit_with_ack` 允许接收端返回投递失败，只有成功交付才确认回执。`McpCatalog::with_ordered_filters` 保留查询参数顺序。`RpcFrames::decode` 接收完整的 JSON 或 SSE。宿主同步 I/O 无法通过丢弃 future 停止时，`RpcTransport::requires_physical_completion` 应返回真，宿主须自行遵守剩余时间。

两种调用适配器的 `with_rpc_observer` 均可订阅请求、发送与接收阶段，回调只接收关联信息，不应阻塞。MCP 的 `pending`、`queued`、`processing`、`submitted` 表示任务仍未结束，单独出现时不触发可播报的工作进度。

## 语音

`voice::VoiceTurnRuntime::new` 接收 `VoiceTurnRuntimeDeps`。宿主提供音频段存储、执行器、TTS 和打断通知，按需接入 ASR 和语音端口。调用 `start_session` 后使用 `on_audio_frame` 输入完整的 PCM16 帧，同一语音段保持采样率和声道数不变。`on_asr_final` 在 Tokio 中启动语音轮。首轮使用音频，工具续轮使用文字。`utterance_id` 应非空且在处理中保持唯一。若收到仍在处理的 ID，运行时返回错误并保留下一段音频。新语音段预拒识只丢弃当前录音。调用 `stop_session` 取消未完成的语音轮并清空缓冲，重新启动必须送入新音频。

每段音频通过所属邮箱读取已提交的会话快照，借用智能体的模型额度进行一次判定。宿主按登记顺序处理输入接管，已入队的工具仍归原会话调度。若新输入被拒识，上一轮可以继续播报，噪声不会写入历史。若新输入被接受，正式会话复用首轮判断结果，提交后才执行工具。前一轮已提交的工具可以继续执行。`SessionEngine` 负责合并窗口和后续工具轮。语音窗口的基础等待时间 `VoiceTurnRuntimeConfig.merge_window_ms` 默认为 4000 毫秒，延长时间 `merge_extend_ms` 默认为 2000 毫秒。符合条件的结果到齐后可提前处理。窗口关闭后，仍有效的真实回执可以触发新的工具轮。举例来说，先收到车窗回执，风速回执在窗外才到，第二次模板只收到风速结果。

`AudioFcPort::answer_after_tools()` 返回 `true` 时，PRE 匹配器将本批全部真实回执交给宿主模板，排除进度占位，模板没有返回有效文本时使用本地兜底。返回 `false` 时，将同批回执按会话顺序放入同一条工具结果消息，交给文本模型继续推理。Java 对应的配置是 `fcAnswerAfterTools`。请直接消费模板参数中的结果，跨批次缓存可能导致重复播报。补播使用原轮次 ID，不发送新的打断或停播指令。

## 文本轮次接管与合并

持续会话通过事件回调接收每一批答复。宿主无需逐条调用 `BaseAgent::invoke`，也无需为每条输入创建 `DuplexStream`。会话引擎负责合并、工具等待和取消，并在该输入的相关工作结束后发出内部结束通知。这个通知用于释放资源或结束单次调用。输入被接管时，可能没有独立的最终答复。

为每个宿主创建 `Arc::new(turns::DuplexTurnRegistry::default())`。需要共享的调用方也可以使用 `turns::DuplexTurnRegistry::global()`。先用 `set_event_sink` 订阅事件，再在 Tokio 中用 `start_turn` 提交 `SingleAgentTurnExecutor` 和 `DuplexTurnStartRequest`。请求包含会话 ID、带 `query` 的消息及可选轮次 ID。会话 ID 不能为空，活动轮次 ID 不得重复。取消时传入轮次 ID，`cancel_turn` 对不存在的轮次返回 `false`。

同一会话出现新的文本轮次时，上一轮收到 `TURN_SUPERSEDED`。已发出的工具可能仍会返回。文本智能体默认等待 2000 毫秒，默认延长时间为 0。窗口内完成的结果可一起生成回答。迟到的工具结果触发有效文本时，较新输入的第一段答复交付后即可收到 `payload.background` 为 `true` 的 `TURN_MERGED`。同一输入分批得到工具答复时，每段收口后单独交付，后续补充答复标为后台事件。`TURN_COMPLETED` 表示该轮结束，已交付的文本不会重复发送。

普通会话按工具组提交顺序，将答复交给本批首个有回执的输入。本地构造的 `DuplexReActAgent` 在会话定义中开启 `mergeBindLatestInput`，选择本批最后一个有回执的输入。两种规则都保留工具回执的原顺序。例如，先调温再调风量，两项结果合并时交给调风量的请求。若调温结果在窗口外才返回，单独的调温答复仍交给原调温请求。没有参与该批次的输入不会收到这条答复。

本地智能体在首次打开会话之前调用 `configure_window(wait_ms, extend_ms)` 固定合并窗口。窗口已固定时返回 `Ok(false)`，逐条输入无需指定时长。语音运行时在启动时尝试装配一次，相同实例的后续输入沿用同一配置。纯文本回答不会刷新在途窗口。
