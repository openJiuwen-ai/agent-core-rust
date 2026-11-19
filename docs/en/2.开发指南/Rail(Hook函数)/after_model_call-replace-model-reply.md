# after_model_call: replace the model reply

`after_model_call` fires after the model returns and before any tool runs. What it rewrites is the complete model reply.

## What it can do

| Action | How | Result |
| --- | --- | --- |
| Replace the reply text | Change `inputs.response.content` | The final answer becomes the new text |
| Drop tool calls | Replace `response` with a plain text message | No tool runs; the round ends here |
| Edit tool call arguments | Change `response.tool_calls[].arguments` | The tool runs with the new arguments; the loop continues |
| Reject disallowed tools | Validate `tool_calls`, replace with plain text | No tool runs |

The payload is `ModelCallInputs`, and `response` is populated:

```rust
pub struct ModelCallInputs {
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}
```

## How to write it

Deserialize `response` into an `AssistantMessage`, mutate it, write it back:

```rust
use openjiuwen_core::models::AssistantMessage;

fn rewrite_response(
    ctx: &mut AgentCallbackContext<'_>,
    f: impl FnOnce(&mut AssistantMessage) -> bool,
) {
    let Some(mut inputs) = model_inputs(ctx) else { return };
    let Some(value) = inputs.response.clone() else { return };
    let Ok(mut message) = serde_json::from_value::<AssistantMessage>(value) else { return };
    if !f(&mut message) {
        return;
    }
    inputs.response = serde_json::to_value(&message).ok();
    ctx.inputs = serde_json::to_value(&inputs).unwrap();
}
```

Returning `bool` to mean "did I change anything" is just the demo's convention; the framework does not read it.

## Three typical uses

**1. Redact or rewrite the text.** Change `content` only, leave tool calls alone.

```rust
rewrite_response(ctx, |message| {
    let original = message.content_str();
    let masked = redact(&original);
    if masked == original {
        return false;
    }
    message.content = json!(masked);
    true
});
```

**2. Drop the tool call.** Replace the whole reply with plain text: no tool runs, and the loop ends this round.

```rust
rewrite_response(ctx, |message| {
    if message.has_tool_calls() {
        *message = AssistantMessage::new("[rail dropped the tool call]");
        return true;
    }
    false
});
```

**3. Edit tool call arguments.** Keep the `tool_calls` structure, swap only `arguments`: the tool runs with the new arguments and the loop continues as usual.

```rust
rewrite_response(ctx, |message| {
    let Some(calls) = message.tool_calls.as_mut() else { return false };
    for call in calls.iter_mut() {
        if call.name == "get_weather" {
            call.arguments = r#"{"city":"Shenzhen"}"#.to_string();
            return true;
        }
    }
    false
});
```

## Boundaries

**1. After rewriting, the loop only looks at whether `tool_calls` remain.** So "drop the call", "edit arguments only", and "replace the whole thing with text" all work — the decision is based on the rewritten result, not on what the model originally produced.

**2. Argument rewrites also update the transcript.** The tool call record stores the rewritten arguments, so later rounds see the same thing.

**3. It still fires when the model call was skipped.** If `before_model_call` already wrote `response`, `after_model_call` fires anyway and can rewrite it again — the later write wins. On a skip, `ctx.extra["llm.skipped_by_rail"]` is `true`, so a rail can tell the difference.

**4. It does not fire when the model call fails.** Failures go to `on_model_exception`.

## Verified behaviour

From `demo_05_after_model`:

| Scenario | Hook behaviour | Model calls | Tool runs | Final output |
| --- | --- | --- | --- | --- |
| A | Redacted the text | 1 | 0 | `请拨打 138****5678 咨询` |
| B | No rewrite | 1 | 0 | unchanged (real number) |
| C | Replaced the tool call with text | 1 | 0 | `[rail 掐掉工具调用]` |
| D | Edited tool arguments only | 2 | 1 | The tool receives `Shenzhen`; ReAct continues |
| E | Allowlisted tool names | 1 | 0 | `[blocked] tool delete_file is not allowed` |

C and E differ: C unconditionally drops every tool call, while E validates first and blocks only what is outside the allowlist.

```bash
cargo run --release --bin demo_05_after_model
```

[Back to the Rail guide](Readme.md)
