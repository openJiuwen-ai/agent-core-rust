# Rails (hook functions)

A rail is an interceptor attached to an agent. The framework fires events at fixed points in the agent lifecycle; a rail reads and writes the context at those points to change how the turn behaves.

This page is the index for the group. Each guide covers one hook and follows the same shape: what it can do, how to write it, and where its edges are. Every example runs.

| Guide | Hook | What it does |
| --- | --- | --- |
| [before_invoke: intercept before the invocation](before_invoke-intercept-before-invoke.md) | `before_invoke` | Short-circuit the whole turn before the agent body starts |
| [before_model_call: skip the model call](before_model_call-skip-model-call.md) | `before_model_call` | Skip the real model call and supply a reply; or rewrite the request |
| [before_tool_call: skip tool execution](before_tool_call-skip-tool-call.md) | `before_tool_call` | Skip tool execution and supply a result; or rewrite the arguments |
| [after_tool_call: replace the tool result](after_tool_call-replace-tool-result.md) | `after_tool_call` | Rewrite the tool result fed back to the model |
| [after_model_call: replace the model reply](after_model_call-replace-model-reply.md) | `after_model_call` | Replace the reply, drop or edit tool calls |
| [after_invoke: replace the final result](after_invoke-replace-final-result.md) | `after_invoke` | Replace the whole invocation result |
| [on_model_exception: handle failures](on_model_exception-handle-failures.md) | `on_model_exception` | Retry the model call, or supply a fallback reply |

Signatures and the full hook list are in the [AgentRail API](../API文档/core/agents/rail/rail.md).

## Three ideas to start with

**1. The event order of one `invoke`.** A normal ReAct turn fires events in this order:

```text
BeforeInvoke
  └─ each loop iteration:
       BeforeModelCall → AfterModelCall
       └─ each tool call: BeforeToolCall → AfterToolCall (OnToolException on failure)
AfterInvoke
InvokeCompleted
```

When a model call fails, an `OnModelException` fires before `AfterModelCall`.

**2. Two fields decide "skip or rewrite".** Inside the `AgentCallbackContext` a hook receives, `ctx.inputs` is the JSON payload for the current event. The same field means different things depending on when you read it:

| Field | In a "before" event | In an "after" event |
| --- | --- | --- |
| `inputs.response` | Non-null → the model is not called; the value becomes this round's reply | Holds the real reply; rewriting it replaces the reply |
| `inputs.tool_result` / `inputs.tool_msg` | `tool_result` non-null → the tool is not executed | Only `tool_msg` is read back; `tool_result` is read-only |

**3. `force_finish` and "skip one step" are different things.**

| Mechanism | Scope | What follows |
| --- | --- | --- |
| Write `inputs.response` / `inputs.tool_result` | Skips the current step only | The loop continues: tools still run, the next round still happens |
| `ctx.request_force_finish(result)` | Ends the whole invocation | Remaining steps do not run |

Use the first when you need "skip this model call, but the tools and the next round still happen"; use the second when you need "stop everything and return this result". When both are present, `force_finish` wins.

## Writing a rail

`AgentRail` is a trait, so you define a struct and implement the methods you care about:

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};

struct AuditRail {
    label: String,
}

#[async_trait]
impl AgentRail for AuditRail {
    fn priority(&self) -> i32 {
        50 // default 50; higher values run first
    }

    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        println!("[{}] tool inputs = {}", self.label, ctx.inputs);
    }
}
```

Register it on an agent:

```rust
use openjiuwen_core::agents::{AgentCard, ReActAgent};

let mut agent = ReActAgent::new(AgentCard::new("demo", "demo", ""));
agent.register_rail(Box::new(AuditRail { label: "audit".into() })).await?;
```

Implement only the hooks you need; every other hook defaults to a no-op.

**Two registration paths, do not mix them:**

- `register_rail(Box<dyn AgentRail>)` — what this guide uses. One rail can override several hooks and share its own fields across them.
- `register_callback(event, Arc<dyn AgentCallback>, priority)` — a callback is bound to exactly one event. Fine for the simplest observers.

## Scope

The shortcut and rewrite semantics in this guide are implemented by `ReActAgent`'s inline loop, so they apply to `ReActAgent` and to hosts assembled from it (`SupervisorAgent`, the workflow `ReActAgentComp`).

`DuplexReActAgent` runs its own `ReactLoop` and differs from what is described here; `ControllerAgent` has no model or tool loop and does not fire these hooks. In the durable runtime the model step reuses the same logic (model shortcuts apply), while tool execution does not pass through rails (tool shortcuts do not apply).

## Companion demos

The examples in this group match `jiuwen_callback_demos` `demo_01`–`demo_07`. Each demo has several scenarios (A/B/C…), and every scenario asserts model-call count, tool-execution count, and final output. So when you want to know whether a hook took effect, read the counters, not the return value.

```bash
cargo run --release --bin demo_01_before_invoke
```

[Back to the developer guide](../../Readme.md)
