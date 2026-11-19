# before_invoke: intercept before the invocation

`before_invoke` fires before the agent body starts. It is the only hook that can end a whole turn without the model ever being called.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Short-circuit the turn | `ctx.request_force_finish(result)` | Skips the entire ReAct loop; `result` becomes the return value |
| Observe / record | Read `ctx.inputs`, `ctx.invocation` | No effect on execution |
| Fail | Return `Err` | The invocation fails immediately |

The payload is `InvokeInputs`:

```rust
pub struct InvokeInputs {
    pub query: Option<String>,
    pub query_payload: Option<serde_json::Value>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>, // None before the call
}
```

Beside `ctx.inputs`, the original query is also available as `ctx.invocation.query`.

## How to write it

Block by keyword. Implement only this one hook:

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

const BLOCKED_TERM: &str = "confidential";

struct BlockSensitiveRail;

#[async_trait]
impl AgentRail for BlockSensitiveRail {
    async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        let query = ctx.invocation.query.clone().unwrap_or_default();
        if query.contains(BLOCKED_TERM) {
            ctx.request_force_finish(json!({
                "output": "[blocked by rail]",
                "result_type": "answer",
            }));
        }
    }
}

agent.register_rail(Box::new(BlockSensitiveRail)).await?;
```

The `result` JSON must have the same shape as a normal return (`{"output": ..., "result_type": "answer"}`). Upstream reads `output` for the final answer; a wrong shape yields an empty string.

## Boundaries

**1. `after_invoke` and `invoke_completed` still fire after a short-circuit.** So cleanup and reporting attached to those two hooks still run even when the turn was blocked. This differs from ADK, where `before_agent` returning content suppresses `after_agent`.

**2. There is no "skip this step" here.** `before_invoke` faces a whole invocation and can only end it with `force_finish`. Step-level shortcuts live in `before_model_call` / `before_tool_call`.

**3. `ctx.inputs.result` is `None` here.** The call has not happened, so there is no result to read.

## Verified behaviour

From `demo_01_before_invoke`:

| Scenario | Hook behaviour | Model calls | Tool runs | Final output |
| --- | --- | --- | --- | --- |
| A | Blocked term, `force_finish` | 0 | 0 | `[rail 拦截]` |
| B | No block | 2 | 1 | model answer |
| C | No rail | 2 | 1 | model answer |

Scenario A with zero model calls and zero tool runs shows the agent body really did not run; B and C show an unblocked turn behaves like the baseline.

```bash
cargo run --release --bin demo_01_before_invoke
```

[Back to the Rail guide](Readme.md)
