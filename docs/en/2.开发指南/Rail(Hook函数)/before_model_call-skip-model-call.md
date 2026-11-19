# before_model_call: skip the model call

`before_model_call` fires before every model call. It has two uses: **rewrite the request** (`messages` / `tools`), or **skip this model call and supply a reply**.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Skip the model, supply a reply | Write `inputs.response` | The LLM is not called; the response becomes this round's reply |
| Rewrite the request | Change `inputs.messages` / `inputs.tools` | The model is called with the new inputs |
| End the turn | `ctx.request_force_finish(result)` | Ends the whole invocation |

The payload is `ModelCallInputs`:

```rust
pub struct ModelCallInputs {
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}
```

## Skipping the model: supply a reply

Once `response` is written the framework returns immediately and **never calls the LLM**. What happens next depends on whether the supplied reply carries tool calls:

| Supplied reply | What follows |
| --- | --- |
| Plain text (no `tool_calls`) | The turn wraps up here; no tool runs |
| With `tool_calls` | The tools run as usual, then the loop enters the next round |

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use openjiuwen_core::models::AssistantMessage;

struct InjectReplyRail;

#[async_trait]
impl AgentRail for InjectReplyRail {
    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        // Unconditional for illustration; real rails should guard this.
        let Some(mut inputs) = model_inputs(ctx) else { return };
        inputs.response =
            serde_json::to_value(AssistantMessage::new("[rail injection]")).ok();
        ctx.inputs = serde_json::to_value(&inputs).unwrap();
    }
}
```

`model_inputs(ctx)` / `write_model_inputs(ctx, f)` are helpers provided by `jiuwen_callback_demos`: they deserialize `ctx.inputs` into `ModelCallInputs`, let you mutate it, and write it back. The equivalent by hand:

```rust
fn write_model_inputs(
    ctx: &mut AgentCallbackContext<'_>,
    f: impl FnOnce(&mut ModelCallInputs),
) {
    let Ok(mut inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
        return;
    };
    f(&mut inputs);
    ctx.inputs = serde_json::to_value(&inputs).unwrap();
}
```

Two things are filled in for a supplied response, so nothing downstream breaks:

- An empty `role` becomes `assistant`;
- Empty `id`s inside `tool_calls` become `rail_call_<uuid>`.

Without the `id` fix, the tool call in the next round's assistant message would not pair with the tool result, and the provider would reject the whole request as an unanswered `tool_call` (HTTP 400).

A supplied `response` that cannot be deserialized as an `AssistantMessage` returns an error rather than being silently ignored — ignoring it would make the framework think the rail supplied nothing and call the model for real.

## Rewriting the request

When you only change the inputs, the model is still called — it just sees something different:

```rust
write_model_inputs(ctx, |inputs| {
    for message in inputs.messages.iter_mut() {
        if message.get("role").and_then(|r| r.as_str()) == Some("user") {
            message["content"] = json!("What is the weather in Shanghai?");
        }
    }
});
```

The rewrite persists: the second model call in the same turn also sees the modified messages.

## Difference from force_finish

This is the easiest thing to confuse.

| | Write `inputs.response` | `request_force_finish` |
| --- | --- | --- |
| Model call | Skipped | Skipped |
| Tool execution | Runs if the supplied reply has `tool_calls` | Does not run |
| Next round | Happens | Does not happen |
| Whole invocation | Continues | Ends immediately |

Write `response` when you need "do not call the model this time, but keep going"; use `force_finish` when you need "stop the whole turn here". When both are present, `force_finish` wins.

## Other boundaries

**1. `after_model_call` still fires on a skip.** Rails can split the work: one injects the reply, another does redaction or validation.

**2. A skipped round does not advance the context and skips request-budget compaction.** A rail that always shortcuts leaves the context where it was, so the model sees the same messages every round. An unconditional shortcut usually means the design is wrong.

**3. `after_model_call` can tell "the model really ran" from "a shortcut happened".** A shortcut sets `ctx.extra["llm.skipped_by_rail"] = true`; the marker is cleared before a real call, so it never leaks into later rounds.

## Verified behaviour

From `demo_02_before_model`:

| Scenario | Hook behaviour | Model calls | Tool runs | Final output |
| --- | --- | --- | --- | --- |
| A | Supplied plain-text response | 0 | 0 | `[rail 伪造回复]` |
| B | `force_finish` | 0 | 0 | `[rail 强制结束]` |
| C | Rewrote messages only | 2 | 1 | model answer (tool args come from the rewritten message) |

```bash
cargo run --release --bin demo_02_before_model
```

[Back to the Rail guide](Readme.md)
