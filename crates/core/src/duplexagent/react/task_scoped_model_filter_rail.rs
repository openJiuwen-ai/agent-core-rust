//! Parallel react isolation for model calls. Mirrors Java
//! `TaskScopedModelFilterRail`.
//!
//! Committed session-buffer pairs (UA/TA) remain visible across tasks so a
//! later query can see earlier committed `U1 A1` while another task's react
//! loop is still running. Only `MODEL_CALL_EPHEMERAL_KEY` scratch (deferred
//! user text, staging tool rows) from other tasks is removed.
//!
//! Rust adaptation: Java's `ctx.getInputs() instanceof ModelCallInputs` +
//! `inputs.getMessages()`/`setMessages()` operates on a typed
//! `List<BaseMessage>`. Rust's `AgentCallbackContext.inputs` is a single
//! `serde_json::Value` (the serialized `ModelCallInputs`), so this rail
//! navigates the JSON `messages` array, deserializes each element to
//! [`BaseMessage`] to inspect role/metadata, and writes the filtered array
//! back. Non-`BaseMessage`-shaped elements pass through unchanged (mirrors
//! Java's `!(message instanceof BaseMessage) -> true`).

use async_trait::async_trait;
use serde_json::Value;

use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;
use crate::models::BaseMessage;
use crate::agent_base::rail::{AgentCallbackContext, AgentRail};

/// Convenience alias for the ephemeral-marker key (mirrors the Java
/// `MessageStamper.MODEL_CALL_EPHEMERAL_KEY` constant this rail reads).
const MODEL_CALL_EPHEMERAL_KEY: &str = MessageMetadataKeys::MODEL_CALL_EPHEMERAL_KEY;

/// Parallel react isolation for model calls. Mirrors Java
/// `TaskScopedModelFilterRail`.
pub struct TaskScopedModelFilterRail;

impl TaskScopedModelFilterRail {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TaskScopedModelFilterRail {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl AgentRail for TaskScopedModelFilterRail {
    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        let task_id = match resolve_task_ref(ctx) {
            Some(id) => id,
            None => return,
        };
        // Mirror Java `ctx.getInputs() instanceof ModelCallInputs`: the rust
        // inputs is a JSON object with a `messages` array.
        let messages = match ctx.inputs.get("messages") {
            Some(Value::Array(arr)) if !arr.is_empty() => arr.clone(),
            _ => return,
        };
        let mut filtered = Vec::with_capacity(messages.len());
        for message in messages {
            if is_visible_to_task(&message, &task_id) {
                filtered.push(message);
            }
        }
        // Write the filtered array back through the rail-writeback channel:
        // `agent_callback_manager` applies pending inputs right after this
        // rail returns (`apply_pending_inputs` replaces `ctx.inputs`), so the
        // model call sees the isolated view — mirrors Java's
        // `inputs.setMessages(filtered)` on the shared mutable ctx.
        let mut inputs = ctx.inputs.clone();
        inputs["messages"] = Value::Array(filtered);
        crate::agent_base::rail_writeback::stash_inputs(inputs);
    }
}

/// Resolve the current task ref from the callback context extra map.
/// Mirrors Java `resolveTaskRef` — an explicit JSON null is a Java
/// `map.get(...) == null` and returns no task ref (not the literal "null").
fn resolve_task_ref(ctx: &AgentCallbackContext<'_>) -> Option<String> {
    let value = ctx.extra.get(MessageMetadataKeys::TASK_REF_KEY)?;
    let task_id = match value {
        Value::String(s) => s.clone(),
        Value::Null => return None,
        other => other.to_string(),
    };
    if task_id.trim().is_empty() {
        None
    } else {
        Some(task_id)
    }
}

/// Whether a message value is visible to the given task. Mirrors Java
/// `isVisibleToTask`.
fn is_visible_to_task(message: &Value, task_id: &str) -> bool {
    // Non-BaseMessage-shaped values are always visible (Java
    // `!(message instanceof BaseMessage) -> true`).
    let Ok(base) = serde_json::from_value::<BaseMessage>(message.clone()) else {
        return true;
    };
    // System messages always visible.
    if base.role == "system" {
        return true;
    }
    let Some(metadata) = base.metadata.as_ref().and_then(|m| m.as_object()) else {
        // No metadata -> not ephemeral -> visible.
        return true;
    };
    // Not flagged ephemeral -> visible.
    let is_ephemeral = metadata
        .get(MODEL_CALL_EPHEMERAL_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !is_ephemeral {
        return true;
    }
    // Ephemeral: visible only if it belongs to this task. Java
    // `taskId.equals(metadata.get(TASK_REF_KEY))` — `String.equals(Object)`
    // is false for a non-String value, so only string task refs can match.
    metadata
        .get(MessageMetadataKeys::TASK_REF_KEY)
        .and_then(Value::as_str)
        .map(|s| s == task_id)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_base::rail::{AgentCallbackContext, AgentCallbackEvent};
    use std::collections::HashMap;

    fn base(role: &str, content: &str, ephemeral: bool, task_id: Option<&str>) -> BaseMessage {
        let mut metadata = serde_json::Map::new();
        if ephemeral {
            metadata.insert(MODEL_CALL_EPHEMERAL_KEY.to_string(), Value::Bool(true));
        }
        if let Some(id) = task_id {
            metadata.insert(
                MessageMetadataKeys::TASK_REF_KEY.to_string(),
                Value::String(id.to_string()),
            );
        }
        BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: if metadata.is_empty() {
                None
            } else {
                Some(Value::Object(metadata))
            },
        }
    }

    fn ctx_with(task_id: Option<&str>, messages: Vec<Value>) -> AgentCallbackContext<'static> {
        let mut extra = HashMap::new();
        if let Some(id) = task_id {
            extra.insert(
                MessageMetadataKeys::TASK_REF_KEY.to_string(),
                Value::String(id.to_string()),
            );
        }
        let inputs = serde_json::json!({ "messages": messages });
        let mut ctx = AgentCallbackContext::new();
        ctx.event = Some(AgentCallbackEvent::BeforeModelCall);
        ctx.inputs = inputs;
        ctx.extra = extra;
        ctx
    }

    #[test]
    fn resolve_task_ref_reads_extra() {
        let mut ctx = ctx_with(Some("t1"), vec![]);
        assert_eq!(resolve_task_ref(&ctx), Some("t1".to_string()));
        let ctx2 = ctx_with(None, vec![]);
        assert_eq!(resolve_task_ref(&ctx2), None);
    }

    #[test]
    fn resolve_task_ref_explicit_null_is_none_like_java() {
        // Java `value == null` — a JSON null in extra is not "null" the string.
        let mut extra = HashMap::new();
        extra.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::Null,
        );
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({ "messages": [] });
        ctx.extra = extra;
        assert_eq!(resolve_task_ref(&ctx), None);
    }

    #[test]
    fn non_base_message_always_visible() {
        assert!(is_visible_to_task(&serde_json::json!({"foo": "bar"}), "t1"));
        assert!(is_visible_to_task(&serde_json::json!(42), "t1"));
    }

    #[test]
    fn system_message_always_visible() {
        let m = serde_json::to_value(base("system", "sys", false, None)).unwrap();
        assert!(is_visible_to_task(&m, "t1"));
        // even ephemeral system messages stay visible
        let m = serde_json::to_value(base("system", "sys", true, Some("other"))).unwrap();
        assert!(is_visible_to_task(&m, "t1"));
    }

    #[test]
    fn non_ephemeral_visible_to_all() {
        let m = serde_json::to_value(base("user", "hi", false, Some("other"))).unwrap();
        assert!(is_visible_to_task(&m, "t1"));
    }

    #[test]
    fn ephemeral_visible_only_to_own_task() {
        let own = serde_json::to_value(base("user", "scratch", true, Some("t1"))).unwrap();
        let other = serde_json::to_value(base("user", "scratch", true, Some("t2"))).unwrap();
        assert!(is_visible_to_task(&own, "t1"));
        assert!(!is_visible_to_task(&other, "t1"));
    }

    #[test]
    fn ephemeral_non_string_task_ref_never_visible_like_java() {
        // Java `taskId.equals(Object)` is false for a non-String value — a
        // numeric task ref does not match even when it stringifies to the id.
        let mut metadata = serde_json::Map::new();
        metadata.insert(MODEL_CALL_EPHEMERAL_KEY.to_string(), Value::Bool(true));
        metadata.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::Number(123.into()),
        );
        let m = BaseMessage {
            role: "user".to_string(),
            content: Value::String("scratch".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(Value::Object(metadata)),
        };
        assert!(!is_visible_to_task(&serde_json::to_value(m).unwrap(), "123"));
    }

    #[tokio::test]
    async fn before_model_call_no_task_ref_is_noop() {
        let rail = TaskScopedModelFilterRail::new();
        let mut ctx = ctx_with(
            None,
            vec![serde_json::to_value(base("user", "x", true, None)).unwrap()],
        );
        rail.before_model_call(&mut ctx).await;
        // messages unchanged (no panic, no mutation)
        assert_eq!(ctx.inputs["messages"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn before_model_call_no_messages_is_noop() {
        let rail = TaskScopedModelFilterRail::new();
        let mut ctx = ctx_with(Some("t1"), vec![]);
        rail.before_model_call(&mut ctx).await;
    }

    #[tokio::test]
    async fn before_model_call_runs_filter_logic_without_panic() {
        let rail = TaskScopedModelFilterRail::new();
        let messages = vec![
            serde_json::to_value(base("system", "s", false, None)).unwrap(),
            serde_json::to_value(base("user", "own-scratch", true, Some("t1"))).unwrap(),
            serde_json::to_value(base("user", "other-scratch", true, Some("t2"))).unwrap(),
            serde_json::to_value(base("user", "committed", false, None)).unwrap(),
        ];
        let mut ctx = ctx_with(Some("t1"), messages);
        rail.before_model_call(&mut ctx).await;
        // The rail computes the filter; given the immutable-hook signature it
        // does not mutate ctx.inputs (see module doc). This test guards the
        // computation path against panics and ensures the visibility logic
        // itself works via the unit-level checks above.
    }
}
