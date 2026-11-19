# after_tool_call: replace the tool result

`after_tool_call` fires after a tool has run, before the result is fed back to the model. It can rewrite that result.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Rewrite the result | Change `inputs.tool_msg` | The model sees the rewritten tool message |
| Observe only | Read `inputs.tool_result` / `inputs.tool_msg` | No effect on execution |

The payload is again `ToolCallInputs`, but this time both `tool_result` and `tool_msg` are populated.

## The key point: edit tool_msg, not tool_result

This is the one trap in this hook. Both fields are in the payload, but **only `tool_msg` is read back into the transcript**:

| Field | Does a rewrite take effect? |
| --- | --- |
| `inputs.tool_msg` | Yes; the model sees the new content |
| `inputs.tool_result` | No; read-only |

The reason: the tool result reaches the model as the tool message (the one with `role: "tool"`), and the transcript's tool message is read back from `tool_msg`. Editing `tool_result` only changes a copy.

Keep `tool_call_id` and `metadata` when you rewrite `tool_msg`:

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

struct AnnotateResultRail;

#[async_trait]
impl AgentRail for AnnotateResultRail {
    async fn after_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        write_tool_inputs(ctx, |inputs| {
            if let Some(mut msg) = inputs.tool_msg.take() {
                let text = msg["content"].as_str().unwrap_or_default().to_string();
                msg["content"] = json!(format!("{text} (simulated data)"));
                inputs.tool_msg = Some(msg);
            }
        });
    }
}
```

Dropping `tool_call_id` leaves this tool message unpaired with its call, and the next request is rejected by the provider. Dropping `metadata` breaks scenarios that pass reference keys through it.

## Combining with before_tool_call

Both hooks can take effect in one tool call: `before_tool_call` rewrites the arguments, then the tool runs with them, then `after_tool_call` rewrites the result. They are independent rail instances, each registered separately.

## Other boundaries

**1. It also fires when execution was skipped.** If `before_tool_call` supplied a `tool_result` and skipped the tool, `after_tool_call` still fires and receives the injected value. So "annotate every tool result" is reliable when attached here.

**2. It does not fire on tool failure.** The failure path fires `on_tool_exception` instead; the two events are mutually exclusive. Attach a separate rail to cover failures.

**3. Rewrites reach the transcript, not the client stream.** The tool result is written to the session stream before this event fires, so the client sees the original while the model sees the rewrite.

## Verified behaviour

From `demo_04_after_tool`:

| Scenario | Hook behaviour | What the model sees |
| --- | --- | --- |
| A | Rewrote `tool_msg` | The original plus "(simulated data)" |
| B | Rewrote `tool_result` only | The original result; `999` never appears |
| C | No rail | The original result |
| D | `before_tool_call` rewrote args + this hook rewrote the result | City is Shenzhen, with the annotation |

Scenario B is the counter-example that demonstrates the field trap.

```bash
cargo run --release --bin demo_04_after_tool
```

[Back to the Rail guide](Readme.md)
