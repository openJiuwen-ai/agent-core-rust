use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Agent callback event types for lifecycle hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentCallbackEvent {
    BeforeInvoke,
    AfterInvoke,
    BeforeModelCall,
    AfterModelCall,
    OnModelException,
    BeforeToolCall,
    AfterToolCall,
    OnToolException,
    BeforeTaskIteration,
    AfterTaskIteration,
}

/// Data for BEFORE/AFTER_INVOKE events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvokeInputs {
    pub query: Option<String>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>,
}

/// Data for BEFORE/AFTER_MODEL_CALL events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCallInputs {
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}

/// Data for BEFORE/AFTER_TOOL_CALL events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallInputs {
    pub tool_call: Option<serde_json::Value>,
    pub tool_name: String,
    pub tool_args: serde_json::Value,
    pub tool_result: Option<serde_json::Value>,
    pub tool_msg: Option<serde_json::Value>,
}

/// Agent callback context — passed to rail/callback hooks.
#[derive(Debug, Clone, Default)]
pub struct AgentCallbackContext {
    pub event: Option<AgentCallbackEvent>,
    pub inputs: serde_json::Value,
    pub extra: HashMap<String, serde_json::Value>,
    pub exception: Option<String>,
    pub retry_attempt: u32,
}

/// AgentRail — base class for lifecycle hooks.
///
/// Rails provide class-based lifecycle hooks with state management
/// and priority-based execution ordering.
#[async_trait]
pub trait AgentRail: Send + Sync {
    fn priority(&self) -> i32 { 50 }

    fn init(&mut self) {}
    fn uninit(&mut self) {}

    async fn before_invoke(&self, _ctx: &AgentCallbackContext) {}
    async fn after_invoke(&self, _ctx: &AgentCallbackContext) {}
    async fn before_model_call(&self, _ctx: &AgentCallbackContext) {}
    async fn after_model_call(&self, _ctx: &AgentCallbackContext) {}
    async fn on_model_exception(&self, _ctx: &AgentCallbackContext) {}
    async fn before_tool_call(&self, _ctx: &AgentCallbackContext) {}
    async fn after_tool_call(&self, _ctx: &AgentCallbackContext) {}
    async fn on_tool_exception(&self, _ctx: &AgentCallbackContext) {}
}
