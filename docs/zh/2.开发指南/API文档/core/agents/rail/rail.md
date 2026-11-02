# openjiuwen_core::agents::rail

在 Agent、模型和 Tool 调用前后扩展行为。Rail 中的异步 I/O 由执行器等待。

源码：`crates/core/src/agent_base/rail/mod.rs`、`agent_rail.rs`、`agent_ref.rs`；公开门面为 `crates/core/src/agents.rs`。

## trait AgentRail

`AgentRail: Send + Sync`，`priority()` 默认返回 `50`，执行时高优先级先运行。默认生命周期钩子为空，可只实现所需钩子。

| 钩子 | 触发位置 |
| --- | --- |
| `before_invoke` / `after_invoke` | Agent 调用前后 |
| `before_model_call` / `after_model_call` | 模型调用前后 |
| `on_model_exception` | 模型异常 |
| `before_tool_call` / `after_tool_call` | Tool 调用前后 |
| `on_tool_exception` | Tool 异常 |
| `on_invoke_completed` | Agent 调用完成 |

`fire_mut(event, ctx)` 提供可写回调入口并返回 `Result<(), BaseError>`；`drain()` 等待 Rail 持有的后台工作。`tools()` / `tool_instances()` / `prompt_sections()` 可在注册时贡献工具与 Prompt。

## AgentCallbackContext / AgentCallbackEvent

上下文提供当前事件和调用输入。`request_retry` 请求重试，`request_force_finish` 请求提前结束；请求由相应执行路径消费。`InvocationContext` 存储单次调用内按键隔离的扩展数据。

## RailExecutor / RailOutcome

执行器围绕实际调用调度 Rail，处理正常结果、重试与强制结束。回调不应跨调用复用可变会话状态；异步方法遵守 trait 的线程约束。

## trait AgentRef

`agents::rail::AgentRef: Send + Sync` 表示回调中的 Agent 引用，与用于选择 Runner 执行对象的 `runner::AgentRef` 不同。

| 方法 | 默认行为与条件 |
| --- | --- |
| `as_base_agent()` | 返回 `Option<&dyn BaseAgent>`，默认 `None` |
| `is_controller_agent()` | 返回 `bool`，默认 `false`；Controller Agent 实现返回 `true` |
| `as_duplex_host_agent()` | 返回 `Option<&dyn DuplexHostAgent>`，默认 `None`；仅在 `duplex_agent` 下存在 |

旧方法 `as_controller_agent()` 已移除。自定义引用应使用 `is_controller_agent()` 实现类型判定。

## Memory rails

`openjiuwen_core::agents::MemoryRail` 需要 `memory-external`；`openjiuwen_core::agents::ReActAgentMemoryRail` 需要 `memory-longterm`，后者也从 `agents::rail` 导出。长期记忆装配见 [memory](../../memory.README.md)。

`ReActAgentMemoryRail` 的变量读取和语义记忆召回失败时记录警告并跳过失败部分，继续当前轮次。该降级行为不改变直接调用 `LongTermMemory` 时的错误契约。注入 Prompt 的记忆放在 `<long_term_memory>...</long_term_memory>` 数据边界内；内容中同名边界标记会替换为方括号形式。`wait_for_memory()` / `drain()` 用于等待后台写入并报告错误。

[返回 rail 总览](../rail.README.md)
