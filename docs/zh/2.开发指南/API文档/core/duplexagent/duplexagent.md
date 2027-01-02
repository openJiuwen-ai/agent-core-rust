# openjiuwen_core::duplexagent

[模块总览](../duplexagent.README.md) · [Java/JNI 本地输入](../../jni/cokpit_device/cokpit_device_api.md) · [Java 与 Rust 源文件映射](../../../../../architecture/duplex-java-rust.csv) · [Java/JNI 会话接口](../../jni/duplexagent/session_engine.md)

双工接口由 `crates/core/src/duplex_agent.rs` 导出。会话实现位于 `duplex_agent/duplex/`，协议适配器位于 `duplex_agent/protocol/`。Java `foundation` 对应的共享组件按职责分布在 `common/`、`models/`、`context/`、`controller/` 和 `agent_base/`。调用方使用下文列出的公开 Rust 路径。

`duplex_agent/duplex/agent/` 装配智能体，`duplex/voice/` 提供音频端口，`duplex/host/` 提供按输入暂存输出的通用队列。前台接管、拒识恢复和补播顺序由 Android 共享宿主决定。使用同一智能体和会话 ID 的文本和语音共享已经提交的历史。

## 入口与依赖

| 使用场景 | 公开入口 | 最小 feature |
| --- | --- | --- |
| 创建本地智能体，读取文本增量和终态 | `DuplexReActAgent`、`react::ReactRuntimeConfig`、`DuplexStream`、`StreamFrame` | `duplex_core` |
| 提交单次输入、接收分段和封口通知 | `turns::{DuplexTurnContext, DuplexTurnExecutor, SingleAgentTurnExecutor, InputObserver}` | `duplex_core` |
| 自行接入模型、工具、上下文和输出 | `DuplexReActAgent::for_sessions`, `SessionOutput`, `session::{SessionEngine, Definition, Bindings, Agent, Session}` | `duplex_core` |
| 判定音频、执行工具并续轮 | `voice::{AudioSegment, AudioSegmentStore, AudioFcPort, VoiceAgentTurnExecutor}` | `duplex_core`，HTTP 客户端另需 `net-http` |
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
- 恢复已提交的文本、语音、打断标记和已配对的工具结果。正式轮拒识会保存用户输入和 `<silent/>`，在途推理和工具不会重新执行。损坏的检查点导致打开失败，未找到记录则开始新对话。
- 要删除历史，调用 `try_release_session(id).await` 并检查返回结果。空白 ID、写入权冲突或删除失败返回错误。`release_session` 记录错误日志。使用自定义后端时，应在停止绑定该后端的实例前清除历史。

本地实例也可在第一次打开会话前调用 `DuplexReActAgent::with_history_store(store, texts)`。显式传入 `SharedCheckpointer` 会为当前实例启用历史恢复，优先于会话的默认存储。实例已启动、已停止或使用外部会话端口时返回错误。`texts` 接收作用域和用户消息，可在模型及匹配器读取窗口时补充转写。返回 `Ok(None)` 或空白文本保留原文，返回错误会使本次窗口读取失败。回调需要支持并发且不能阻塞，读取结果不覆盖已提交的检查点。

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

开启 `concurrentPolicy` 后，新的短工具可按 B1 策略取消其他组中排队的长工具。如果取消立即生效，引擎会在同一事件内重新检查同组结果。满足放行条件的结果立即入队，无需等待其他轮次的输出或持久化回执。正在执行的工具仍需确认停止后才能归还并发额度。

`SessionOutput::new(lookup)` 由宿主按作用域、代次和 `view.environment["inputId"]` 查找 `Arc<Endpoint>`。工具轮的 `origin_id` 标识批次。`Endpoint::new(observer)` 将逐段文本、封口和结束分别交给 `SessionObserver::on_segment`、`on_sealed` 和 `on_end`。跳号或交付失败时 `on_failure` 接收错误，重复片段和重复封口会被忽略。端点已经解绑时返回 `CLOSED`。

默认 `ReceiptBoundary::Commit` 在 U 提交后发布 `completed()`，端点仍可收到 T。`for_sessions_with_options(definition, bindings, ReceiptBoundary::AfterFollowUps, None)` 会等到关联工具、输出和写入收尾。本地调用用它回收绑定。已提交的请求在工作收尾前被取消时返回 `CANCELLED`，会话提前关闭时返回 `FAILED`。DA 使用委派终态。两种等待方式都通过 `Output` 交付正常回答。

## 会话契约

1. 在 Tokio 运行时中调用 `DuplexReActAgent::for_sessions`。角色 `SA` 处理本地输入，`DA` 需要提供 `Bindings.replies`。配置为 JSON 对象，匹配器名必须存在于 `bindings.matchers`，且在 `pre`、`race` 中唯一。配置不合法时返回 `PortError`。
2. `DuplexReActAgent::open_session` 用租户、智能体、设备和会话 ID 定位一个实例。四项均不能为空，智能体 ID 必须与定义相同。同一作用域并发打开共享首次加载。历史有最低版本要求时在初始属性传入 `minRevision`。
3. `Session::submit` 接收非空 `input_id` 和正的剩余时间。仅 `DA` 输入需要非空 `reply_to`。同一代会话内重用输入 ID 会取得同一回执。通过 `admitted()` 观察接纳，通过 `completed()` 观察输入处理结果。`SA` 的 `COMMITTED` 表示本轮已提交，工具后续输出通过 `Output` 送达。
4. `Model::generate` 依次提交从 1 开始的帧，用 `final_answer` 结束。执行器使用 `BoundCall::report` 绑定当前调用。取消请求后，模型或工具实际停止时才释放容量。保存超时后先用 `Context::lookup` 核对未确认的部分，再按配置重试。
5. `Session::cancel` 取消指定目标，`Session::release` 关闭单个作用域。`DuplexReActAgent::stop_sessions("DRAIN")` 等待在途工作，默认最多 30 秒，`"CANCEL"` 立即请求关闭。重复停止共享同一回执。

`SessionEngine::start_with_diagnostics` 可选地接收代际、邮箱状态或 `TRACE` 和 JSON 事件。观察器按每个邮箱的处理顺序调用，不应阻塞或重入会话。诊断事件可能包含原始对话。默认入口 `SessionEngine::start` 不采集这些事件。`Handle::canceller` 返回与停止确认分离的取消函数，`ToolEffects` 保存 `Tools::confirm` 按顺序提交的操作。

### 输入改写与超时

`Hooks::before_invoke` 每次受理只执行一次，可改写正文、增删业务属性。输入 ID、回复目标、剩余预算或保留属性有变化，或钩子失败、超时时，整次改写回退到原请求。`query` 由生效的正文生成。删除本次输入的业务属性后，同名快照值重新可见。匹配器、模型和新增历史使用生效的正文，工具续轮沿用所属输入的属性。`after_invoke` 观察生效的请求及终态回执。

在 `Definition.config_json` 中设置以下选项。

- `historyLoadTimeoutMs` 是每代会话加载初始历史的独立时限，取正整数，默认 2000 毫秒，原为固定 30000 毫秒。慢存储可显式增大该值。超时会令本次打开失败，后续可重新打开。
- `passOnMatcherTimeout` 默认为空数组。元素必须是 `requiredMatchers` 中不重复的名称，不能同时出现在 `stopOnError` 中。只有所列匹配器自身超时且轮次仍有预算时才按未命中继续。显式拒绝、回调异常和整轮超时均不放行。

### 阶段回调与归档

- `Hooks::stage_hooks` 和 `Tools::stage_tools` 可分别返回 `StageHooks` 和 `StageTools`。引擎在装配时按端口实例解析一次，同一工具执行器的多个注册名共享绑定。默认沿用旧接口。启用阶段回调后，同一阶段只执行一次。
- `HookContext` 提供作用域、代次、有效期和本次负载。请求元数据只透传 `rail.request.*` 及 `Hooks::metadata_keys` 显式允许的可编辑属性，保留键会导致装配失败。业务副作用按投影 ID 暂存，确认时才生效。撤销只移除对应投影，工具组退役时调用 `release_group` 清理临时绑定。
- `Context::archive_engine` 可返回 `ArchiveEngine`。`prepare_archive` 在邮箱外异步处理整段用户或工具输入及回答。必须原样返回归档键，保持消息顺序、身份及保留元数据。超时、失败或无效改写会回退到整段原稿，失效轮次的迟到结果会被丢弃。自管快照的 `publish_prepared` 须同步保留原历史前缀并追加完整批准段。发布失败会阻止新工具派发。
- `Snapshot::with_segment` 只派生新快照。`Snapshot.history` 与 `View.history` 的 Rust 类型从 `Arc<[Message]>` 调整为 `session::SnapshotRows`。构造时可用 `.into()` 转换。克隆和追加共享不可变历史，迭代及序列化无需展开为连续切片，JSON 仍是数组。
- `Agent::reload_definition` 拒绝更换智能体 ID 或在 SA 与 DA 间切换。同一代输入重试复用原回执，完成后只保留幂等回执至会话释放。正的输入预算按整毫秒向下取整，最少 1 毫秒。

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

### 协议兼容性

- `McpPayload::request_schema` 只读取 `_input_schema` 中与当前工具同名的非空对象。`prepare_for_tool` 优先按它补默认值和校验，缺失时使用注册卡。调用级校验失败不会再次套用注册卡。
- `McpCallAdapter::with_status_messages` 为单个客户端绑定 `McpTaskStatusMessagePolicy`，可通过 `with_token_extractor` 提取排队、运行与恢复标记。回执保留原始消息。`with_control_auth` 为取消或停止请求单独绑定 `McpControlAuth`。发送时才取凭证，回调返回 `None` 表示宿主不可用。只有未收到结果帧、明确收到 HTTP 401 且凭证有效更新时，符合条件的控制请求才可重试一次。不会由此重放业务调用。
- `RpcFailure` 新增 `kind: RpcFailureKind`，结构体字面量需补此字段。`RpcFailure::new` 默认使用 `Unknown`，已知的本地错误可用 `RpcFailure::classified`。A2A 已绑定任务在流正常提前结束或明确的 `TransportIo` 中断后可向原端点单次回查。超时、取消、协议错误、交付失败和对端拒绝不触发回查。

## 单次音频输入

宿主将一段 PCM16 写入 `AudioSegmentStore`，以唯一的 `utterance_id` 关联 `transcript`。调用 `VoiceAgentTurnExecutor::new(agent, fc, segments, max_tool_rounds)` 后可通过 `DuplexTurnExecutor::run_turn` 提交并等待正式轮完成。

需要自行控制提交时，先打开本地会话，再调用 `SingleAgentTurnExecutor::bind` 或 `VoiceAgentTurnExecutor::bind` 获取 `turns::LocalInvocation`。绑定属于同一智能体、作用域和代际。文本和语音都在 Tokio 运行时中直接调用 `Arc::new(binding).submit()` 获取 `RequestReceipt`。端点保留至完成，提交后通过原会话按输入标识取消。

本地语音绑定默认在 `Input.attributes` 设置 `duplex.preemptActiveRound=false`。输入立即排队，保留自己的截止时间和合并顺序，不触发对活动推理或待重试输入的抢占。上一轮仅等待工具时可以处理下一句。普通文本和未指定该属性的输入沿用会话默认抢占策略。

连续语音可用 `HttpAudioFcClient::with_interruptible_tool(name)` 或实现 `AudioFcPort::interruptible_tool` 指定一个可抢占的工具名。非空名称为本次输入开启抢占，并设置 `duplex.rejoinTool`。空白名称仍按默认策略排队。

当未播报的工具答复被用户输入抢占，下一条同名工具计划可将原批次整体并入新窗口。所有工具组必须与新计划使用同一配置版本，且原截止时间必须晚于窗口延长后的结束时间。等待和延长时长按新输入入箱时的配置计算。只合并完整的终态结果，进度、重试和委派不参与。重合并保留原截止时间，不重复执行工具。

宿主可通过 `turns::InputObserver::rejection_matcher()` 返回本次语音的拒识器，默认返回 `None`。正式用户轮在同一上下文上并发调度 `rejector_llm` 和音频 FC，匹配等待受输入预算和 `matcherMs` 限制，模型完成后最多再等待 `raceMs`。仅及时、静默且不带工具的 `Match::Hit` 可以拒识。未命中、异常、超时或无效候选沿用模型结果。静默拒识提交用户输入和 `<silent/>`，不执行落败计划，也不播报标记。

独立的 `Session::evaluate(input)` 只读接口适用于无 `reply_to` 的 SA 输入，不写历史、不交付正文、不执行工具。未绑定正式拒识器的语音可显式调用一次 `LocalInvocation::evaluate()`，通过后再提交以复用结果。已绑定正式拒识器或已提交的输入不能再次判定。

`AudioFcPort::answer_after_tools()` 默认为 `false`，工具回执交给文本模型续轮。启用后，可通过 `VoiceAgentTurnExecutor::with_summarizer` 接收本批真实回执。纯进度批次静默处理。宿主负责录音、ASR、当前输入选择、拒识恢复、补播和 TTS。设备运行时已移至 Android 示例的共享宿主，旧版 `VoiceTurnRuntime` 不再由 Core 导出。

## 持续会话与输入取消

1. 在首次打开会话前调用 `agent.configure_window(wait_ms, extend_ms)`。如需等待真实回执，可用 `configure_window_with_progress(wait_ms, extend_ms, false)` 关闭超时进度。两个时长均以毫秒计。配置固定后再次设置返回 `Ok(false)`。
2. 每次输入创建 `DuplexTurnContext::new(turn_id, session_id, message)`。文本消息使用非空 `query`。通过 `with_observer` 绑定实现 `InputObserver` 和 `SessionObserver` 的宿主对象。`before_submit` 在正式提交前核验输入，返回 `Ok(false)` 会阻止入队。
3. 调用 `SingleAgentTurnExecutor::run_turn`，同一会话可同时有多个在途输入。`match_tools` 只接收当前文本工具批次，返回 `Ok(None)` 沿用模型，`Ok(Some(text))` 直接给出回答，空串表示静默。
4. 观察者从 `on_sealed` 接收每段正文，执行结果只报告终态。丢弃仍在运行的 future 仅撤销这次输入。宿主可用 `turns::OutputQueue` 暂存封口结果，按输入实例调用 `discard` 或按入队顺序调用 `release`。宿主自行决定何时切换前台和播放晚到结果。

普通会话按工具组提交顺序，将答复交给本批首个有回执的输入。本地构造的 `DuplexReActAgent` 在会话定义中开启 `mergeBindLatestInput`，选择本批最后一个有回执的输入。两种规则都保留工具回执的原顺序。例如，先调温再调风量，两项结果合并时交给调风量的请求。若调温结果在窗口外才返回，单独的调温答复仍交给原调温请求。没有参与该批次的输入不会收到这条答复。
