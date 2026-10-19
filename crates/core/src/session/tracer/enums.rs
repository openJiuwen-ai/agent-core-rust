//! Tracer enums - mirrors Java `com.openjiuwen.core.session.tracer.{NodeStatus,
//! InvokeType, TracerHandlerName}` plus the idiomatic Rust dispatch enum
//! `TracerEvent` (replaces Java's reflection-based `@TriggerEvent` + method-name
//! string dispatch).
//!
//! Design vs Java (core-rust-sink 2.1b Commit 3 - Tracer "full idiomatic
//! redesign"):
//! - Java `@TriggerEvent` annotates methods; `CallbackManager` reflects over
//!   methods, resolves snake<->camel names, and invokes by name. Rust replaces
//!   this with a closed `TracerEvent` enum carrying typed payloads - no
//!   reflection, no name conversion, compile-checked dispatch.
//! - The 22 agent `on_*` methods (Start/End/Error x7 invoke types + LlmRequest)
//!   collapse to 4 `AgentEvent` variants carrying an `InvokeType`, since the
//!   per-type handlers are identical except for the invoke-type string. This
//!   also fixes Java's latent `InvokeType.EVALUATOR` typo (`"evalutor"`) that
//!   broke decorator-driven evaluator tracing (the enum variant maps directly
//!   to the handler, no string concatenation).

use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::session::interrupt::GraphInterrupt;

// ---- NodeStatus (Java `NodeStatus` enum) ----

/// Span lifecycle status (Java `NodeStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeStatus {
    Start,
    Finish,
    Running,
    Interrupted,
    Error,
}

impl NodeStatus {
    pub fn value(self) -> &'static str {
        match self {
            NodeStatus::Start => "start",
            NodeStatus::Finish => "finish",
            NodeStatus::Running => "running",
            NodeStatus::Interrupted => "interrupted",
            NodeStatus::Error => "error",
        }
    }

    pub fn from_value(s: &str) -> Option<Self> {
        match s {
            "start" => Some(NodeStatus::Start),
            "finish" => Some(NodeStatus::Finish),
            "running" => Some(NodeStatus::Running),
            "interrupted" => Some(NodeStatus::Interrupted),
            "error" => Some(NodeStatus::Error),
            _ => None,
        }
    }
}

impl std::fmt::Display for NodeStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

// ---- InvokeType (Java `InvokeType` enum) ----

/// What kind of invocation a span traces (Java `InvokeType`).
///
/// NOTE: Java's `EVALUATOR` variant has wire value `"evalutor"` (typo). The Rust
/// port corrects the wire value to `"evaluator"` - the typo only existed to be
/// string-concatenated into a method name in the reflection dispatch, which the
/// enum-dispatch redesign eliminates. The variant name is preserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvokeType {
    Prompt,
    Llm,
    Plugin,
    Workflow,
    Chain,
    Retriever,
    Evaluator,
}

impl InvokeType {
    pub fn value(self) -> &'static str {
        match self {
            InvokeType::Prompt => "prompt",
            InvokeType::Llm => "llm",
            InvokeType::Plugin => "plugin",
            InvokeType::Workflow => "workflow",
            InvokeType::Chain => "chain",
            InvokeType::Retriever => "retriever",
            // Corrected from Java's "evalutor" typo (see struct doc).
            InvokeType::Evaluator => "evaluator",
        }
    }

    pub fn from_value(s: &str) -> Option<Self> {
        match s {
            "prompt" => Some(InvokeType::Prompt),
            "llm" => Some(InvokeType::Llm),
            "plugin" => Some(InvokeType::Plugin),
            "workflow" => Some(InvokeType::Workflow),
            "chain" => Some(InvokeType::Chain),
            "retriever" => Some(InvokeType::Retriever),
            // Accept both the corrected and the legacy typo'd spellings on read.
            "evaluator" | "evalutor" => Some(InvokeType::Evaluator),
            _ => None,
        }
    }
}

impl std::fmt::Display for InvokeType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

// ---- TracerHandlerName (Java `TracerHandlerName` enum) ----

/// CallbackManager registration keys for the two tracer handlers
/// (Java `TracerHandlerName`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TracerHandlerName {
    TraceAgent,
    TracerWorkflow,
}

impl TracerHandlerName {
    pub fn value(self) -> &'static str {
        match self {
            TracerHandlerName::TraceAgent => "tracer_agent",
            TracerHandlerName::TracerWorkflow => "tracer_workflow",
        }
    }
}

impl std::fmt::Display for TracerHandlerName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

/// The per-parent-node workflow-handler key Java builds in `Tracer.trigger`:
/// `"tracer_workflow"` for the root (empty `parent_node_id`), else
/// `"tracer_workflow." + parentNodeId`.
pub fn workflow_handler_key(parent_node_id: &str) -> String {
    if parent_node_id.is_empty() {
        TracerHandlerName::TracerWorkflow.value().to_string()
    } else {
        format!(
            "{}.{}",
            TracerHandlerName::TracerWorkflow.value(),
            parent_node_id
        )
    }
}

// ---- TraceException (workflow on_invoke exception union) ----

/// The exception a workflow `on_invoke` may carry. Java checks
/// `exception instanceof GraphInterrupt` to set `INTERRUPTED` instead of
/// recording an error; anything else is an error.
#[derive(Debug)]
pub enum TraceException {
    GraphInterrupt(GraphInterrupt),
    Error(BaseError),
}

impl TraceException {
    /// The error message (mirrors Java `exception.getMessage()`).
    pub fn message(&self) -> String {
        match self {
            TraceException::GraphInterrupt(g) => format!("{g}"),
            TraceException::Error(e) => e.message().to_string(),
        }
    }
}

impl std::fmt::Display for TraceException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TraceException::GraphInterrupt(g) => std::fmt::Display::fmt(g, f),
            TraceException::Error(e) => std::fmt::Display::fmt(e, f),
        }
    }
}

// ---- TracerEvent (idiomatic dispatch enum) ----

/// Closed event enum replacing Java's `@TriggerEvent`-annotated methods.
///
/// `Agent` events route to the `tracer_agent` handler; `Workflow` events route
/// to `tracer_workflow.<parent_node_id>`. Each variant carries its typed payload
/// (no `Map<String,Object>` kwargs, no snake<->camel bridging).
#[derive(Debug)]
pub enum TracerEvent {
    Agent(AgentEvent),
    Workflow(WorkflowEvent),
}

impl TracerEvent {
    /// The handler-name key this event routes to (agent -> `tracer_agent`;
    /// workflow -> `tracer_workflow.<parent_node_id>`).
    pub fn handler_key(&self) -> String {
        match self {
            TracerEvent::Agent(_) => TracerHandlerName::TraceAgent.value().to_string(),
            TracerEvent::Workflow(w) => workflow_handler_key(&w.parent_node_id()),
        }
    }
}

/// Agent-span events (Java `TraceAgentHandler`'s 22 `on_*` methods collapsed to
/// 4 variants x `InvokeType`).
#[derive(Debug)]
pub enum AgentEvent {
    /// `on_<type>_start` - sets start_time / invoke_type / inputs / name / meta_data.
    Start {
        invoke_type: InvokeType,
        invoke_id: String,
        inputs: Value,
        instance_info: Option<Map<String, Value>>,
    },
    /// `on_<type>_end` - sets end_time / outputs / elapsed_time.
    End {
        invoke_type: InvokeType,
        invoke_id: String,
        outputs: Value,
    },
    /// `on_<type>_error` - sets end_time / error / elapsed_time.
    Error {
        invoke_type: InvokeType,
        invoke_id: String,
        error: Value,
    },
    /// `on_llm_request` - appends running data to on_invoke_data.
    Running {
        invoke_id: String,
        data: Map<String, Value>,
    },
}

/// Workflow-span events (Java `TraceWorkflowHandler`'s 8 `on_*` methods).
#[derive(Debug)]
pub enum WorkflowEvent {
    /// `on_call_start` - opens a span; spreads `metadata` onto span fields.
    CallStart {
        invoke_id: String,
        parent_node_id: String,
        metadata: Map<String, Value>,
        inputs: Value,
        need_send: bool,
        source_ids: Vec<String>,
    },
    /// `on_pre_invoke` - records component inputs; spreads `component_metadata`.
    PreInvoke {
        invoke_id: String,
        parent_node_id: String,
        inputs: Value,
        component_metadata: Map<String, Value>,
        need_send: bool,
    },
    /// `on_pre_stream` - appends a stream-input chunk.
    PreStream {
        invoke_id: String,
        parent_node_id: String,
        chunk: Value,
        need_send: bool,
    },
    /// `on_invoke` - records completion or an exception (GraphInterrupt ->
    /// INTERRUPTED, else error).
    Invoke {
        invoke_id: String,
        parent_node_id: String,
        on_invoke_data: Option<Value>,
        exception: Option<TraceException>,
    },
    /// `on_interact` - records interactive inputs; spreads `component_metadata`.
    Interact {
        invoke_id: String,
        parent_node_id: String,
        inputs: Value,
        component_metadata: Map<String, Value>,
        need_send: bool,
    },
    /// `on_post_stream` - appends a stream-output chunk (no emit).
    PostStream {
        invoke_id: String,
        parent_node_id: String,
        chunk: Value,
    },
    /// `on_post_invoke` - records outputs (no emit).
    PostInvoke {
        invoke_id: String,
        parent_node_id: String,
        outputs: Value,
        inputs: Value,
    },
    /// `on_call_done` - closes a span; sets end_time / outputs / elapsed_time.
    CallDone {
        invoke_id: String,
        parent_node_id: String,
        outputs: Value,
    },
}

impl WorkflowEvent {
    pub fn invoke_id(&self) -> &str {
        match self {
            WorkflowEvent::CallStart { invoke_id, .. }
            | WorkflowEvent::PreInvoke { invoke_id, .. }
            | WorkflowEvent::PreStream { invoke_id, .. }
            | WorkflowEvent::Invoke { invoke_id, .. }
            | WorkflowEvent::Interact { invoke_id, .. }
            | WorkflowEvent::PostStream { invoke_id, .. }
            | WorkflowEvent::PostInvoke { invoke_id, .. }
            | WorkflowEvent::CallDone { invoke_id, .. } => invoke_id,
        }
    }

    pub fn parent_node_id(&self) -> String {
        match self {
            WorkflowEvent::CallStart { parent_node_id, .. }
            | WorkflowEvent::PreInvoke { parent_node_id, .. }
            | WorkflowEvent::PreStream { parent_node_id, .. }
            | WorkflowEvent::Invoke { parent_node_id, .. }
            | WorkflowEvent::Interact { parent_node_id, .. }
            | WorkflowEvent::PostStream { parent_node_id, .. }
            | WorkflowEvent::PostInvoke { parent_node_id, .. }
            | WorkflowEvent::CallDone { parent_node_id, .. } => parent_node_id.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_status_value_roundtrip() {
        for s in [
            NodeStatus::Start,
            NodeStatus::Finish,
            NodeStatus::Running,
            NodeStatus::Interrupted,
            NodeStatus::Error,
        ] {
            assert_eq!(NodeStatus::from_value(s.value()), Some(s));
        }
        assert_eq!(NodeStatus::from_value("nope"), None);
        assert_eq!(format!("{}", NodeStatus::Error), "error");
    }

    #[test]
    fn invoke_type_evaluator_typo_accepted_on_read() {
        // Corrected wire value on emit:
        assert_eq!(InvokeType::Evaluator.value(), "evaluator");
        // Legacy Java typo still accepted on read (cross-build tolerance):
        assert_eq!(
            InvokeType::from_value("evalutor"),
            Some(InvokeType::Evaluator)
        );
        assert_eq!(
            InvokeType::from_value("evaluator"),
            Some(InvokeType::Evaluator)
        );
        assert_eq!(InvokeType::from_value("llm"), Some(InvokeType::Llm));
        assert_eq!(InvokeType::from_value("??"), None);
    }

    #[test]
    fn tracer_handler_name_values() {
        assert_eq!(TracerHandlerName::TraceAgent.value(), "tracer_agent");
        assert_eq!(TracerHandlerName::TracerWorkflow.value(), "tracer_workflow");
    }

    #[test]
    fn workflow_handler_key_format() {
        // Root (empty parent_node_id) -> bare "tracer_workflow" (Java `Tracer.trigger`
        // only appends ".<id>" when parent_node_id is non-empty).
        assert_eq!(workflow_handler_key(""), "tracer_workflow");
        assert_eq!(workflow_handler_key("node_7"), "tracer_workflow.node_7");
    }

    #[test]
    fn event_handler_key_routing() {
        let agent = TracerEvent::Agent(AgentEvent::End {
            invoke_type: InvokeType::Llm,
            invoke_id: "i1".into(),
            outputs: Value::Null,
        });
        assert_eq!(agent.handler_key(), "tracer_agent");

        let wf = TracerEvent::Workflow(WorkflowEvent::CallDone {
            invoke_id: "w1".into(),
            parent_node_id: "p2".into(),
            outputs: Value::Null,
        });
        assert_eq!(wf.handler_key(), "tracer_workflow.p2");
    }
}
