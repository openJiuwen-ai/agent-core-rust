# on_model_exception: handle failures

`on_model_exception` fires after a model call fails. Three ways out: **retry**, **supply a fallback reply**, or **let the error through**.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Retry | `ctx.request_retry(delay_seconds)` | The model is called again |
| Fallback reply | Write `inputs.response` | The error is swallowed; the response becomes this round's reply |
| Observe / pass through | Do nothing | The error propagates unchanged |

The payload is `ModelCallInputs` (`response` is `None` here). The error message is in `ctx.exception`, and the current attempt number is in `ctx.retry_attempt` (starting at 0).

## Retry

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};

struct RetryRail;

#[async_trait]
impl AgentRail for RetryRail {
    async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.request_retry(0.0); // seconds; 0 retries immediately
    }
}
```

`request_retry` makes the framework really call the model again and increments `retry_attempt`.

**Retries have no built-in limit.** An unconditional `request_retry` retries forever. The rail must stop itself by counting attempts:

```rust
async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
    if ctx.retry_attempt < 2 {
        ctx.request_retry(0.0);
    }
    // Past the limit, request nothing and let the error propagate.
}
```

## Fallback reply

Writing `response` swallows the error and treats the value as this round's model reply:

```rust
use openjiuwen_core::models::AssistantMessage;

if let Some(mut inputs) = model_inputs(ctx) {
    inputs.response =
        serde_json::to_value(AssistantMessage::new("[fallback reply]")).ok();
    ctx.inputs = serde_json::to_value(&inputs).unwrap();
}
```

From there the normal success path resumes: `after_model_call` still fires, tools still run, and the loop continues.

## Precedence

When all three outcomes could apply, the order is:

```text
fallback reply > request_retry > let the error through
```

The reasoning: a fallback is a terminal decision, a retry is "try again". If the rail supplied a reply, it has already decided not to retry.

To "retry twice, then fall back", branch on `retry_attempt` inside one rail — request a retry for the first two, write `response` on the third.

## Boundaries

**1. `ctx.exception` is cleared after a fallback.** The failure was recovered, so it must not leak into later hooks.

**2. A fallback sets `ctx.extra["model.exception.handled"] = true`.** Downstream hooks can use it to tell that this round was recovered.

**3. `force_finish` has no effect here.** The exception branch only honours a fallback reply and a retry request; a `force_finish` flag is never consumed.

**4. `after_model_call` still fires once retries are exhausted.** It fires at the end of every attempt, including the failing one.

## Verified behaviour

From `demo_07_on_model_exception` (the model's 0th call throws, simulating a 503):

| Scenario | Hook behaviour | Model calls | Tool runs | Outcome |
| --- | --- | --- | --- | --- |
| A | No rail | 1 | 0 | error propagated |
| B | Observe only | 1 | 0 | error propagated |
| C | `request_retry` | 3 | 1 | returns normally |
| D | Retried twice, then let it through | 3 | 0 | error propagated |
| E | Supplied a fallback reply | 1 | 0 | `[rail 兜底回复]` |

Scenario C's three calls are: one failure, one retry, one summary after the tool ran. Scenario D proves the retry limit is really controlled by the rail.

```bash
cargo run --release --bin demo_07_on_model_exception
```

[Back to the Rail guide](Readme.md)
