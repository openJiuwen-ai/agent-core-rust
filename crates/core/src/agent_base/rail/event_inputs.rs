//! 事件载荷类型：`EventInputs` 标记 trait 与三种输入。

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Event inputs (payload types)
// ---------------------------------------------------------------------------

/// Marker trait for the per-event input payload.
///
/// Java's `EventInputs` is an empty interface implemented by `InvokeInputs`/
/// `ModelCallInputs`/`ToolCallInputs`. Rust keeps the marker trait so the
/// context's `inputs` field can hold any of them, but in practice callers
/// serialize the payload to `serde_json::Value` (the cross-rail/JNI boundary
/// is JSON), so `inputs` is stored as `Value` and the typed structs are
/// serde (de)serializable helpers.
pub trait EventInputs: Serialize {}

/// Data for BEFORE/AFTER_INVOKE events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvokeInputs {
    pub query: Option<String>,
    /// Raw query payload (java `Object queryPayload`) — JSON-transparent at
    /// the rail/JNI boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_payload: Option<serde_json::Value>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>,
}
impl EventInputs for InvokeInputs {}

/// Data for BEFORE/AFTER_MODEL_CALL events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCallInputs {
    /// Messages for the current model request. A rail may mark injected
    /// messages with `metadata.rail_transient = true`; core budget compaction
    /// excludes those messages when saving durable conversation history.
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}
impl EventInputs for ModelCallInputs {}

/// Data for BEFORE/AFTER_TOOL_CALL events.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallInputs {
    pub tool_call: Option<serde_json::Value>,
    pub tool_name: String,
    pub tool_args: serde_json::Value,
    pub tool_result: Option<serde_json::Value>,
    pub tool_msg: Option<serde_json::Value>,
}
impl EventInputs for ToolCallInputs {}
