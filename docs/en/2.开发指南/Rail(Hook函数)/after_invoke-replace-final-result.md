# after_invoke: replace the final result

`after_invoke` fires after the ReAct loop finishes and before the result returns to the caller. It can **replace the whole return value**.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Replace the result | `ctx.request_force_finish(result)` | The return value becomes `result` |
| Observe only | Read `ctx.inputs["result"]` | No effect on the return |

The payload is `InvokeInputs`, and `result` is populated:

```rust
pub struct InvokeInputs {
    pub query: Option<String>,
    pub query_payload: Option<serde_json::Value>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>,
}
```

The original result produced by the model is in `ctx.inputs["result"]["output"]`.

## How to write it

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

struct ReplaceFinalRail;

#[async_trait]
impl AgentRail for ReplaceFinalRail {
    async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        let original = ctx.inputs["result"]["output"]
            .as_str()
            .unwrap_or("")
            .to_string();
        println!("original answer: {original}");

        ctx.request_force_finish(json!({
            "output": "[replaced by rail]",
            "result_type": "answer",
        }));
    }
}
```

Again, `result` must have the same shape as a normal return (`output` + `result_type`).

## How it differs from the other hooks

This is the only hook that can change the final return value. The others change intermediate products:

| Hook | What it changes | What still happens afterwards |
| --- | --- | --- |
| `after_model_call` | This round's model reply | Tool execution, the next round |
| `after_tool_call` | The tool result | The next model call |
| `before_invoke` | Nothing has started yet | The entire loop |
| `after_invoke` | The final return value | Only `invoke_completed` |

## Boundaries

**1. `invoke_completed` still fires after the replacement, and sees the replaced value.** So "report the final result" is reliable when attached to `invoke_completed`. Conversely, calling `force_finish` from `invoke_completed` has no effect — no checkpoint consumes it afterwards.

**2. Model and tool calls have already happened.** Replacing the result does not reduce the number of actual calls.

**3. The difference from `before_invoke` is not just timing.** A `before_invoke` short-circuit means the model is never called; an `after_invoke` replacement happens after the cost is already paid, and its value is changing the exit, not saving calls.

## Verified behaviour

From `demo_06_after_invoke`:

| Scenario | Hook behaviour | Model calls | Tool runs | Final output |
| --- | --- | --- | --- | --- |
| A | `force_finish` replaced the result | 2 | 1 | `[rail 替换后的最终结果]` |
| B | Observe only | 2 | 1 | the model's original answer |

Both scenarios confirm `invoke_completed` fires; A additionally confirms it sees the replaced value.

```bash
cargo run --release --bin demo_06_after_invoke
```

[Back to the Rail guide](Readme.md)
