# openjiuwen_core::agents

[模块总览](../agents.README.md)

源码门面：`crates/core/src/agents.rs`；共享契约、ReAct 实现和 Controller Agent 实现分别位于私有目录 `agent_base/`、`react_agent/`、`controller_agent/`。外部 Rust 代码统一使用 `openjiuwen_core::agents`。

## 核心类型

| API | 用途 |
| --- | --- |
| `BaseAgent` | Agent 的调用、流式调用、能力管理、提示词和回调契约。实现包括 [DuplexReActAgent](../duplexagent/duplexagent.md) |
| `AgentFactory` | 供 `ResourceMgr::add_agent` 注册的线程安全工厂。无参调用返回 `Box<dyn BaseAgent>` |
| `ReActConfig` | 模型、Prompt、上下文和迭代配置；始终公开 |
| `ReActAgent` | 内置 ReAct Agent；需要 `react_agent` |
| `ReactTaskExecutor` | 将 ReAct 调用接入 Controller 的 `TaskExecutor`；需要同时启用 `react_agent` 和 `controller` |
| `AgentCard` | Agent id、名称、描述以及输入输出声明 |
| `AbilityManager` / `BaseAbilityManager` / `Ability` | 注册、解析和执行 Tool 或 Agent 能力 |
| `AgentResult`、`Artifact`、`Part` | Agent 结果及其多媒体/结构化内容 |
| `ControllerAgent` | 将 Controller 任务执行能力包装成 Agent；需要 `controller_agent` |
| `AgentCallback` / `AgentCallbackManager` | 管理回调实现和生命周期事件 |
| `PromptMode`、`PromptSection`、`SystemPromptBuilder` | 组合 System Prompt |
| `InterruptRequest`、`ToolCallInterruptRequest` 等 | 表达 Tool 或 Agent 的中断请求 |

## 分组门面

- `agents::rail`：`AgentRail`、`AgentCallbackContext`、`AgentCallbackEvent`、`RailExecutor`、`RailOutcome`、重试和强制结束请求。
- `agents::skills`：`Skill`、`SkillManager`、`SkillUtil`、`GitHubTree`，始终公开。
- `agents::runtime`：可恢复 ReAct runtime、Tool 决策、交互请求、执行快照、会话存储、预算类型和上下文压缩链；需要 `react_agent`。
- `agents::agent_registry`：ReAct / Controller Agent 的进程内注册表，条目分别需要 `react_agent` / `controller_agent`，见[注册表接口](agent_registry.md)。

`ReActAgent` 在普通和流式调用中都保留同一批工具调用的原始顺序。`BeforeToolCall` 改写工具名或参数后，Agent 按批内位置核对并更新当前调用的历史，保留原始 ID。即使同批调用复用了 ID，也不会覆盖另一项。模型服务如要求唯一 ID，调用方仍需满足该要求。

`MemoryRail` 需要 `memory-external`；`ReActAgentMemoryRail` 需要 `memory-longterm`。这两个类型不存在于不含对应 feature 的构建中。

```rust
use openjiuwen_core::agents::{AgentCard, ReActConfig};
use openjiuwen_core::agents::rail::AgentRail;

fn describe(card: &AgentCard, _config: &ReActConfig) {
    println!("agent={:?}", card);
}

fn install_rail<T: AgentRail + 'static>(_rail: T) {}
```

## ReActConfig

`ReActConfig::new()` 与 `Default::default()` 的默认值一致：`model_provider="openai"`、`max_iterations=5`、`prompt_mode="full"`；模型名、密钥、地址和 Prompt 模板名为空，模板和处理器列表为空，其余可选配置为 `None`，上下文配置使用 `ContextEngineConfig::default()`。实际调用模型前应配置有效的模型连接和请求参数。

字段支持 serde 默认值，部分 JSON 配置可以反序列化。旧名 `ReActAgentConfig` 保留为带 `#[deprecated]` 的类型别名，JSON 字段名不因 Rust 类型改名而改变。新代码使用 `ReActConfig`；Java/JNI 的 `ReActAgentConfig` 类名以 Java 绑定为准。

`ReActAgent::with_config` 保留空提示词构建器。显式调用 `configure` 后应用模板。默认情况下，仅顶层 `model_provider`、`api_key` 或 `api_base` 变化时清除模型。启用下文的执行选项后，`model_client_config` 或 `model_config_obj` 变化也会重建自动创建的模型。宿主用 `set_llm(Some(model))` 注入的模型只受顶层三项影响。调用 `set_llm(None)` 可恢复按配置创建模型。

默认路径串行执行工具，`ReActConfig` 的字段和 JSON 结构保持不变。`BaseAbilityManager::execute` 和单次调用都将字符串结果编码为 JSON 文本。普通调用的返回值包含 `error` 字段时触发 `OnToolException`，其余情况及快捷结果触发 `AfterToolCall`。每次调用只触发其中一个。使用 `allow_global_tools(false)` 可关闭进程级工具查找，`inject_host_tool_call_id(false)` 关闭内部调用 ID 注入。

### 可选执行策略

宿主通过独立的执行选项启用详细结果和回调。以下示例要求 `react_agent` 特性。

```rust
use openjiuwen_core::agents::{AgentCard, IterationLimitAction, ReActAgent, ReActExecutionOptions};

let mut agent = ReActAgent::new(AgentCard::new("demo", "demo", ""));
let mut options = ReActExecutionOptions::default();
options.parallel_tool_calls = true;
options.on_max_iterations = IterationLimitAction::ReturnObservations;
agent.configure_execution(Some(options));
```

`configure_execution(None)` 恢复默认路径。设置 `Some(options)` 后，`parallel_tool_calls` 默认关闭。开启后按[工具卡](../tools/tool.md)限制分组，组内隔离 `extra`，按调用顺序合并结果。`IterationLimitAction::Error` 默认返回迭代耗尽错误，`ReturnObservations` 附上本轮工具消息，`FinalAnswer` 额外请求一次不带工具的最终回答。

`AbilityManager::execute` 继续返回只含 `result` 和 `tool_message` 的 `ToolExecutionEntry`。新方法 `execute_detailed` 返回 `ToolExecutionOutcome`，包含 `execution_error` 和 `dispatched`。旧派发器无需实现新方法，默认将返回条目视为已派发的正常业务结果。详细模式下业务对象的 `error` 字段不会触发异常回调。远端执行阶段为 `dispatch_unknown` 时，`dispatched=true` 只表示尝试过派发。

通过基础或 P2P 管理器的 `execute` 调用本地工具时，字符串结果在 `tool_message.content` 中保留 JSON 引号。P2P 混合批次中的 Agent 回复保持原样。原单次 A2A 调用仍将远端调用错误包装为 `AgentToolExecutionError`，需要区分取消、派发前失败和未知结果的调用方可使用 `execute_detailed`。

P2P 详细派发由运行时在发送时判断状态。空收件人或未注册的收件人会在本地被拒绝，`dispatched=false`。委托消息总线后如果无法确认结果，阶段为 `dispatch_unknown`，应先核实远端执行结果再决定后续操作。

开启并行后，基础管理器同时检查本地声明和实际工具卡，包括从全局注册表取得的实例。任一侧要求独占、两侧资源键冲突或暂时无法读取注册表时，调用按串行处理。仅由前置回调解析的别名可以并行准备，改写后按实际目标再次检查。

`OnToolException` 改写的 `tool_msg` 和元数据会传给 `AfterToolCall` 及下一轮模型。工具调用 ID 由原调用确定。只有异常回调显式调用 `request_retry` 且请求未被其他回调消费时，ReAct 才重新执行该工具，最多重试 100 次。每次尝试都会调用 `BeforeToolCall`，最终仅收尾一次。拒绝、取消、强制结束、派发结果未知和工具完成后的转换或通知失败均禁止重试。仅结果转换失败时，跳过异常回调，执行收尾并向调用方返回错误。对有副作用的工具，宿主应先确认可以安全重放。

`tool_result` 帧的 `payload.tool_result` 是 JSON 字符串。工具正常返回时保留原始业务数据，包括表示业务失败的对象。执行抛出异常时，最终失败帧在 `AfterToolCall` 完成后生成，`error` 字段使用最终的 `tool_msg.content`。回调移除已有异常消息时，调用报错，避免回退到原始异常。需要重试时，中间失败帧只含固定错误说明。参数和正常业务数据不受异常消息脱敏保护。

`react_loop_invoke`、`react_loop_stream` 及其 `_with_context` 变体独占本轮上下文。`InvocationContext::get` 只查询宿主扩展。即使启用 `configure_execution(Some(...))`，这些入口也不会发布共享句柄或记录回调的上下文变更。需要在回调中读写本轮模型上下文时，请选用共享会话入口。

`react_loop_invoke_shared_session` 和 `react_loop_stream_shared_session` 借用 `&Session`。Rail 可通过 `ctx.invocation.get::<tokio::sync::Mutex<ModelContext>>(SHARED_MODEL_CONTEXT_KEY)` 获取当前上下文，常量由 `agents::rail` 导出。`BeforeModelCall` 的消息修改对当轮请求生效，调用其他回调前须释放锁。另见 [Python ReActAgent](../../py/single_agent.README.md)。

同时修改模型输入和共享上下文时，同一新增消息按出现次数合并。窗口已裁掉的历史消息不会因临时插入的提示词重新进入当轮请求。使用共享会话入口且未提供显式业务会话 ID 时，`InvokeInputs.conversation_id` 为空。需要持久化标识的回调应从 Session 读取。

**Rail 扩展与错误详情**

`SHARED_MODEL_CONTEXT_KEY` 由 `agents::rail` 导出。`InvocationContext::get` 优先返回键和类型都匹配的宿主扩展。Core 单独保存取消令牌和本轮上下文句柄，不覆盖同名扩展。克隆 `InvocationContext` 只会复制对本轮上下文的弱引用，调用结束后该句柄可能已失效。

下表其他常量均由 `agents` 导出。读取工具状态时，请区分回调的 `extra` 和错误的 `details()`。一次重试开始前，Core 会清除上次尝试的两个工具状态键。

| 使用位置 | 常量 | 含义 |
| --- | --- | --- |
| `ctx.invocation` | `SHARED_MODEL_CONTEXT_KEY` | 共享会话入口提供的本轮模型上下文 |
| `ctx.extra` | `EXTRA_TOOL_STAGE_KEY`、`EXTRA_TOOL_DISPATCHED_KEY` | 回调可读取的 `openjiuwen.tool_stage` 和 `openjiuwen.tool_dispatched` |
| `BaseError::details()` | `TOOL_STAGE_KEY`、`TOOL_DISPATCHED_KEY` | 错误详情中的 `tool_stage` 和 `dispatched`，字段可能缺失 |
| 工具阶段 | `TOOL_STAGE_INPUT_CONVERSION`、`TOOL_STAGE_VALIDATION`、`TOOL_STAGE_NOT_FOUND`、`TOOL_STAGE_RESULT_CONVERSION`、`TOOL_STAGE_CANCELLED` | 输入转换、校验、查找、结果转换和取消。其他阶段也可能出现，例如 `dispatch_unknown` |
| Rail 错误分类 | `RAIL_ERROR_KIND_KEY`、`RAIL_ERROR_KIND_ABORT`、`RAIL_ERROR_KIND_CANCELLED` | 错误详情中的 `rail_error_kind` 可标识主动拒绝或取消。统一判断取消可使用 `agents::is_cancelled_error` |

## 会话上下文和取消

`ReActAgent::session_context_mut(&mut self, session_id)` 按存储 ID 借用本 Agent 已加载的上下文。不存在时返回 `None`。编辑后调用 `save_session_context(&session).await`，持久化错误以 `BaseError` 返回。`clear_session_context(session_id)` 只移除本地副本。共享会话的回调和系统提示词使用显式业务会话标识，工具改写后按最终目标检查独占与资源约束。独立资源允许先行，已启动的调用不会被抢占。改写到同一资源时需等待占用者退出。

`BeforeInvoke` 拒绝或取消时，普通和共享会话入口都直接返回错误，不执行 `AfterInvoke`，也不保存被拒绝的输入。

`react_loop_invoke`、`react_loop_stream` 及其 `_with_context` 入口在模型失败时保留失败现场的输入并调用一次 `AfterInvoke`。工具回调或派发失败导致循环退出时，默认直接返回错误。两类普通失败都保留已完成的工具轮次，不额外保存失败轮次。若模型调用与 `AfterInvoke` 均报错，原入口返回 `AfterInvoke` 的错误。

`react_loop_invoke_shared_session` 和 `react_loop_stream_shared_session` 在前置回调通过后，遇到模型或工具阶段失败会保存清理后的中断历史，并将调用级输入和异常传给 `AfterInvoke`。取消已获准的请求，或显式设置 `retain_tool_facts_on_abort=true` 后发生工具阶段错误时，原入口也执行中断收尾。上述中断收尾回调报错时保留原始错误。

| 场景 | 原入口 | 共享会话入口 |
| --- | --- | --- |
| 模型或工具回调请求强制结束 | 保留上次完整检查点 | 保存本轮输入和已完成的工具调用与结果，移除未完成的调用 |
| 串行 `BeforeToolCall` 请求强制结束 | 即使嵌套事件改写 `ctx.event`，也不派发当前工具，不再触发后续工具的前置回调 | 同原入口 |
| 串行工具执行后请求强制结束 | 默认仍可收到下一项的 `BeforeToolCall` 通知，停止派发 | 立即停止后续回调和派发 |
| 写入模型回答 | 保存内容、工具调用和推理内容 | 额外保存模型提供的 `name` 和 `metadata` |
| 自动保存检查点失败 | 回答或完整工具轮次的告警保留阶段（`answer` 或 `tool round`）、会话 ID 和错误消息 | 告警只记录错误码。两类入口都保留原调用结果 |

原入口默认只响应取消令牌。自定义模型或回调错误中的 `tool_stage=cancelled`、`rail_error_kind=cancelled` 仍按普通错误处理。共享会话入口或显式调用 `configure_execution(Some(...))` 后，Core 还会通过 `agents::is_cancelled_error` 识别取消标记。普通模型终止仍触发异常回调和流式错误帧。

宿主可在分发前获取 `InvocationContext::cancellation_token()`。调用令牌的 `cancel()` 会中断等待中的模型或工具调用，并执行调用级收尾。取消后若 `AfterInvoke` 需要异步等待，Tokio 运行时须启用时间驱动，Core 最多等待 1 秒。若在该回调中取消，Core 跳过 `InvokeCompleted`。正常收尾不受此时限约束。宿主应等待执行返回，自行管理已派发到外部的操作。

模型主动取消时，Core 跳过 `OnModelException`、重试和兜底回复。工具组收到取消或 `request_force_finish` 后停止派发排队项。注册未参与本轮调用的独占工具不会阻塞其他独立工具。

`react_loop_stream` 在 `AfterInvoke` 之前交付模型回答，回调强制结束时不会额外合成回答帧。`react_loop_stream_shared_session` 在 `AfterInvoke` 和 `InvokeCompleted` 成功后才发送最终帧。默认丢弃中断轮次中不完整的工具组。显式设置 `retain_tool_facts_on_abort=true` 后保留已发起的调用及已处理结果，回调未完成时仅保留提示，未返回结果的调用由宿主核实后处理。

## ReactTaskExecutor

需要同时启用 `react_agent` 和 `controller`。独立使用 ReActAgent 时无需此适配器；仅启用 `react_agent` 不会编译它，也不会启用 Controller 运行时。需要该适配器的消费方应在现有 `react_agent` 配置中显式增加 `controller`；默认 `full` 配置已包含两者。

公开路径为 `openjiuwen_core::agents::ReactTaskExecutor`，构造函数为 `new(card: AgentCard, react_config: ReActConfig, task_manager: Arc<AsyncTaskManager>) -> Self`，其中 `AsyncTaskManager` 从 `openjiuwen_core::controller` 导入。它为每个任务创建 ReAct Agent 和独立会话，输出任务完成或失败块；当前不支持暂停和取消。旧的 `controller::ReactTaskExecutor` 路径已移除。

## 上下文压缩链（Compression Chain）

`agents::runtime::compression_chain` 提供可插拔的预压缩链：在 offloader 之后、终态 `FullCompactProcessor` 之前，按配置顺序执行已启用的压缩层，把消息压到目标预算。它是终态压缩前的节流器，不替代 `FullCompactProcessor`；随 `react_agent` 编译。

**链默认关闭，兜底与重试默认生效**：`CompressionChainConfig::default()` 的 `enabled` 为 `false`，此时 `CompressionChain::run` 直接返回 `Ok(None)`，不构造链处理器，链执行路径不改变原有管线。但 `FullCompactProcessor` 的重试、兜底策略与超预算拒绝由 context pipeline 在链关闭时同样应用，默认值为 `transient_retries=2`、`fallback=Bounded{max_summary_chars:8192,max_message_chars:4096}`、`skip_existing_summary=true`、`reject_fallback_over_budget=true`；溢出阶梯 `overflow_ladder.enabled` 默认关闭。需要回滚到旧行为时，显式配置 `transient_retries=0`、`fallback=Legacy`、`reject_fallback_over_budget=false`；宿主可通过 `ReactRuntimeConfig::compression_chain` 覆盖这些值。

**公开类型**：

| 类型 | 说明 |
| --- | --- |
| `CompressionChain` | 无状态执行器。`run` 按配置顺序执行已启用层；禁用时返回 `Ok(None)`，成功时返回 `Option<ChainOutcome>`，并把链遥测写入 `ExecutionSnapshot::compression["chain"]` |
| `CompressionChainConfig` | 整链配置。`enabled` 主开关（默认 `false`）；`layers` 有序层列表（默认 Dialogue、CurrentRound、RoundLevel 三层且全部关闭）；`target_ratio` 停止阈值比例（默认 0.7）；`max_llm_calls_per_prepare` 每次预处理的 LLM 调用上限（默认 1） |
| `CompressionLayerConfig` | 单层配置：`kind`、`enabled`（默认 `false`）、可选 `trigger_ratio`、`keep_recent` 和层专属 `options` |
| `CompressionLayerKind` | `Dialogue`、`CurrentRound`、`RoundLevel`、`SessionMemory`、`MicroCompact`；当前执行前三种，后两种只解析并在遥测中标记为跳过 |
| `RuleCompressionConfig` | 规则压缩开关；当前仅保留 `enabled` 字段（默认 `false`），尚未执行 |
| `ChainStopReason` | 停止原因：`TargetReached`、`LlmBudgetExhausted`、`LayersExhausted` |
| `ChainLayerOutcome` | 单层遥测：是否执行/触发/改变、压缩前后 Token、移除条数、耗时、跳过或拒绝原因、失败标记与首个错误 |
| `ChainOutcome` | 整链结果：`changed`、各层结果 `layers` 和 `stop_reason` |
| `OverflowLadderConfig` | 上下文溢出阶梯：`enabled`（默认 `false`）、`ratios`（默认 `[0.85, 0.65, 0.5]`）、`max_attempts`（默认 3）；摘要调用因上下文窗口溢出失败时，按比例缩小输入后重试 |

`CompressionChainConfig` 的其余字段与默认值：`rule_compression.enabled=false`、`overflow_ladder.enabled=false`、`transient_retries=2`（摘要调用瞬时重试，0 关闭）、`retry_base_delay_ms=1000`、`fallback=Bounded{max_summary_chars:8192,max_message_chars:4096}`、`reject_fallback_over_budget=true`。`skip_existing_summary=true` 仅存在于 `FullCompactProcessorConfig`，chain 配置面没有该字段。

```rust
use openjiuwen_core::agents::runtime::{CompressionChainConfig, CompressionLayerKind};

let mut config = CompressionChainConfig::default();
assert!(!config.enabled);
config.enabled = true;
// 默认层顺序为 Dialogue → CurrentRound → RoundLevel，默认均关闭。
config.layers[0].enabled = true;
assert_eq!(config.layers[0].kind, CompressionLayerKind::Dialogue);
```

同一配置也可按 serde 结构反序列化（字段均有默认值），例如 `{"enabled": true, "layers": [{"kind": "Dialogue", "enabled": true}]}`。

## 兜底策略与运行时配置

`FallbackPolicy` 决定 LLM 摘要不可用时的兜底方式：

- `Bounded { max_summary_chars, max_message_chars }`：默认策略（8192/4096），跳过已被标记为摘要的消息（`skip_existing_summary=true`），对单条消息与总长截断；
- `Legacy`：旧实现，按原样拼接最后若干条消息，逐字节回滚；
- `Drop`：不生成兜底摘要，保留原历史。

`FullCompactProcessorConfig` 的 `reject_fallback_over_budget=true` 表示兜底摘要仍超窗时拒绝应用并保留原历史。

`ReactRuntimeConfig` 新增字段：`state_message_tail`（默认 `false`，状态消息尾部化）、`compression_chain`（默认 `enabled=false`）、`max_tool_field_chars`（默认 8192，0 关闭）、`max_feedback_retries`（默认 2）、`max_repair_retries`（默认 2）。

`ToolOutcome::Failure` 新增 `message: Option<String>`（默认 `None`，工具失败诊断回填）；`ReactPosition` 新增 `feedback_retries`、`repair_retries`（旧快照缺字段按 0 兼容）。

## 预算计数器 EstimateTokenCounter

`agents::runtime::budget::EstimateTokenCounter` 实现 `context::TokenCounter`，以 `max(len/3, 1)` 估算 Token，与仓库内统一的 ÷3 估算公式共用同一定义点。它的测量范围与 `ByteTokenCounter` 相同（消息和工具 Schema 的完整 JSON 序列化），只是除数由 1 改为 3；`ReactRuntimeConfig::default()` 与 `ContextEngine` 默认使用它。估算结果只用于窗口预算，不应作为 Provider 的最终计费数据。

## 生命周期约束

Agent 通常由 `runner::ResourceMgr` 持有并通过工厂创建；注册后应保持 `AgentCard` 的身份字段稳定。异步回调必须遵守 trait 的 `Send + Sync` 要求；同次调用内的扩展数据可使用 `InvocationContext`，跨轮次状态则通过 Session 或 runtime 的状态提供器保存。

## 旧路径

历史文档中的 `openjiuwen_core::single_agent::*` 以及 `foundation` 路径不属于当前外部门面。`agent_base`、`react_agent`、`controller_agent` 和 `skills` 也不是公开根模块；新代码请使用本文列出的 `agents` 路径。

## 相关接口

- [rail](rail.README.md)：生命周期回调
- [agent_registry](agent_registry.md)：进程内 Agent 注册与移除
