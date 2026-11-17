# openjiuwen_core::agents::rail

Extends behavior around Agent, model, and Tool calls. The executor awaits async I/O in rails.

Source: `crates/core/src/agent_base/rail/mod.rs`, `agent_rail.rs`, and `agent_ref.rs`; public facade: `crates/core/src/agents.rs`.

## trait AgentRail

`AgentRail: Send + Sync`. `priority()` defaults to `50`; higher priorities run first. Lifecycle hooks default to no-ops, so implementations may override only those needed.

| Hook | Trigger |
| --- | --- |
| `before_invoke` / `after_invoke` | Before/after Agent invocation |
| `before_model_call` / `after_model_call` | Before/after model invocation |
| `on_model_exception` | Model failure |
| `before_tool_call` / `after_tool_call` | Before/after Tool invocation |
| `on_tool_exception` | Tool failure |
| `on_invoke_completed` | Agent invocation completion |

`fire_mut(event, ctx)` provides a mutable callback entry and returns `Result<(), BaseError>`. `drain()` waits for background work owned by the rail. `tools()`, `tool_instances()`, and `prompt_sections()` can contribute tools and prompt sections during registration.

Every lifecycle hook receives `&mut AgentCallbackContext` and may rewrite `ctx.inputs` in place. Rails across an FFI boundary (such as JNI) cannot share a mutable object and still write their changes back to the active context through `rail_writeback`.

## Step-level shortcuts

After three of the hooks, `ReActAgent` checks whether `ctx.inputs` already holds an answer. If it does, the step is skipped and the loop continues with that answer; otherwise the step runs normally.

| Hook | Field written | Effect |
| --- | --- | --- |
| `before_model_call` | `inputs.response` (`AssistantMessage`) | The model is not called; the response becomes this round's reply. If it carries `tool_calls`, the tools still run and the loop continues. `after_model_call` still fires |
| `before_tool_call` | `inputs.tool_result` (any non-null JSON) | The tool is not executed; the value is fed back to the model as the tool result. Write `{}` for an empty result. Only `after_tool_call` fires, never `on_tool_exception` |
| `on_model_exception` | `inputs.response` (`AssistantMessage`) | The error is swallowed and the response becomes this round's reply; takes precedence over `request_retry` |

- `request_force_finish` still takes precedence over a shortcut and ends the whole invocation; a shortcut skips only the current step.
- A written `response` without a `role` defaults to `assistant`, and empty `id`s in its `tool_calls` are filled in so they pair with the tool results. A value that cannot be deserialized as an `AssistantMessage` returns an error.
- A model shortcut sets `ctx.extra["llm.skipped_by_rail"] = true` so `after_model_call` can tell it apart; an exception fallback sets `ctx.extra["model.exception.handled"] = true`.
- A model shortcut skips request-budget compaction and does not advance the context; a rail that always shortcuts makes the model see the same context repeatedly.
- Supported only by `ReActAgent` (including the Supervisor and workflow components built on it); `DuplexReActAgent` and `ControllerAgent` do not support it. In the durable runtime the model shortcut applies, while the tool shortcut does not (its tool execution does not pass through rails).

## AgentCallbackContext / AgentCallbackEvent

The context carries the active event and invocation inputs. `request_retry` requests a retry; `request_force_finish` requests early completion. The corresponding execution path consumes these requests. `InvocationContext` stores keyed extension data within an invocation.

## RailExecutor / RailOutcome

The executor schedules rails around the actual call and handles completion, retry, and force-finish outcomes. Avoid sharing mutable session state across invocations, and preserve the trait thread bounds.

## trait AgentRef

`agents::rail::AgentRef: Send + Sync` represents an Agent reference in callbacks. It differs from `runner::AgentRef`, which selects a Runner execution object.

| Method | Default behavior and conditions |
| --- | --- |
| `as_base_agent()` | Returns `Option<&dyn BaseAgent>`; defaults to `None` |
| `is_controller_agent()` | Returns `bool`; defaults to `false`; the Controller Agent implementation returns `true` |
| `as_duplex_host_agent()` | Returns `Option<&dyn DuplexHostAgent>`; defaults to `None`; available only with `duplex_agent` |

The former `as_controller_agent()` method has been removed. Custom references should implement `is_controller_agent()` for the type check.

## Memory rails

`openjiuwen_core::agents::MemoryRail` requires `memory-external`. `openjiuwen_core::agents::ReActAgentMemoryRail` requires `memory-longterm`; the latter is also exported from `agents::rail`. See [memory](../../memory.README.md) for memory construction.

If variable reads or semantic memory recall fail, `ReActAgentMemoryRail` logs a warning, skips the failed portion, and continues the turn. This fallback does not change errors from direct `LongTermMemory` calls. Injected memory is wrapped in a `<long_term_memory>...</long_term_memory>` data boundary; matching markers inside the content are replaced with square-bracket forms. `wait_for_memory()` / `drain()` waits for background writes and reports errors.

[Back to rail overview](../rail.README.md)
