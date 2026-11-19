# before_tool_call: skip tool execution

`before_tool_call` fires before every tool call. It can **rewrite the arguments**, or **skip execution and supply a result**.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Skip execution, supply a result | Write `inputs.tool_result` (any non-null JSON) | The tool does not run; the value becomes the tool result |
| Rewrite arguments | Change `inputs.tool_args` | The tool runs with the new arguments |
| Rewrite the tool name | Change `inputs.tool_name` | A different tool is invoked |
| End the turn | `ctx.request_force_finish(result)` | Ends the whole invocation |

The payload is `ToolCallInputs`:

```rust
pub struct ToolCallInputs {
    pub tool_call: Option<serde_json::Value>,
    pub tool_name: String,
    pub tool_args: serde_json::Value,
    pub tool_result: Option<serde_json::Value>, // None before the call
    pub tool_msg: Option<serde_json::Value>,    // None before the call
}
```

## Skipping execution: write tool_result

As soon as `tool_result` is non-null the tool does not run and that value becomes the result of the call:

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

struct BlockToolRail;

#[async_trait]
impl AgentRail for BlockToolRail {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        write_tool_inputs(ctx, |inputs| {
            inputs.tool_result = Some(json!({"error": "blocked", "skipped": true}));
        });
    }
}
```

`write_tool_inputs(ctx, f)` is a helper from the demo crate: it deserializes `ctx.inputs` into `ToolCallInputs` and writes it back. Writing it directly works too:

```rust
let mut inputs = tool_inputs(ctx);
inputs.tool_result = Some(json!({"blocked": true}));
ctx.inputs = json!(inputs);
```

**To skip with an empty result, write `{}` explicitly.** The test is "non-null", so `{}` is a valid skip; omitting the field or writing `null` lets the tool run as usual.

After a skip:

1. The framework synthesizes a tool message from the supplied value, filling in the `id` so it pairs with the `tool_call` in the assistant message;
2. `after_tool_call` fires (**not** `on_tool_exception`);
3. The next round begins, and the model summarizes from that result.

Step 1 is not optional: skipping execution without producing a tool message leaves the next request with an unanswered `tool_call`, which the provider rejects.

**A supplied `{"error": ...}` shape still counts as a skip, not a failure.** The tool never ran, so `on_tool_exception` must not fire. This keeps existing logic that raises an error card from `on_tool_exception` from reporting a false alarm.

## Rewriting arguments

When `tool_result` is not written, the tool runs as usual — just with different inputs:

```rust
let mut inputs = tool_inputs(ctx);
inputs.tool_args = json!({"city": "Shenzhen"});
ctx.inputs = json!(inputs);
```

The rewrite affects this execution only, and the tool call recorded in the transcript is updated to match.

## Three easy mistakes

**1. `_skip_tool` is not a public contract.** It is an internal convention of the duplex path, and `ReActAgent` does not read it. Writing `_skip_tool` into `ctx.extra` does not skip the tool.

**2. `tool_result` must be written during the `BeforeToolCall` round.** Every fire rebuilds `ctx.inputs` from a fixed payload, so a value written in an earlier event is overwritten.

**3. `force_finish` is not a tool skip.** It ends the whole invocation: remaining tools do not run, the model is not called again, and it never sees the tool result. To "skip this tool but let the model continue", write `tool_result`.

| | Write `tool_result` | `request_force_finish` |
| --- | --- | --- |
| Tool execution | No | No |
| Later model calls | Yes (summarizes the result) | No |
| Whole invocation | Continues | Ends immediately |

## Event chain

Exactly **one** event fires per tool call:

| Path | Event fired |
| --- | --- |
| Execution succeeded | `after_tool_call` |
| Execution failed | `on_tool_exception` |
| Execution skipped | `after_tool_call` |
| `force_finish` set | No further event; remaining tools do not run |

So attach to `after_tool_call` to cover all tool results (success and skip), and to `on_tool_exception` to detect real execution failures.

## Verified behaviour

From `demo_03_before_tool`:

| Scenario | Hook behaviour | Tool runs | Model calls | Notes |
| --- | --- | --- | --- | --- |
| A | Supplied `tool_result` | 0 | 2 | The second round sees the injected result and summarizes |
| B | Wrote `_skip_tool` | 1 | — | No effect; the tool still runs |
| C | Rewrote `tool_args` only | 1 | — | The tool receives `Shenzhen` |
| D | No rail | 1 | — | Baseline |
| E | `force_finish` | 0 | 1 | The turn ends; the result never goes back to the model |

```bash
cargo run --release --bin demo_03_before_tool
```

[Back to the Rail guide](Readme.md)
