//! Tracer subsystem - mirrors Java `com.openjiuwen.core.session.tracer.*`.
//!
//! Idiomatic Rust redesign (core-rust-sink 2.1b Commit 3): replaces Java's
//! reflection-based `@TriggerEvent` dispatch + snake/camel name bridging with a
//! closed `TracerEvent` enum and typed handlers. See `enums.rs` for the design
//! rationale.

pub mod decorator;
pub mod enums;
pub mod handlers;
pub mod span;
pub mod span_manager;
pub mod tracer;
pub mod workflow_utils;

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/tracer.rs 整体挪入
// （session 子模块收 pub(crate)，外部测试挪入 crate 内部；迁移自 Java Span/SpanManager/Tracer 相关）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::{Map, json};

    use crate::session::callback::CallbackManager;
    use crate::session::stream_emitter::StreamWriterManager;
    use super::span::{Span, SpanKind, TraceAgentSpan, TraceWorkflowSpan};
    use super::span_manager::SpanManager;
    use super::tracer::Tracer;

    // ---------- Span ----------

    #[test]
    fn span_basic_construction() {
        let span = Span::new("trace-1", "invoke-1", Some("parent-1"));
        assert_eq!(span.trace_id, "trace-1");
        assert_eq!(span.invoke_id, "invoke-1");
        assert_eq!(span.parent_invoke_id.as_deref(), Some("parent-1"));
    }

    #[test]
    fn span_update_with_map() {
        let mut span = Span::new("trace-1", "invoke-1", None);
        // startTime is epoch millis in Rust (Java used LocalDateTime).
        span.set_field("startTime", json!(1700000000000_i64));
        span.set_field("status", json!("running"));
        span.set_field("inputs", json!({"key": "value"}));
        assert_eq!(span.start_time, Some(1700000000000));
        assert_eq!(span.status.as_deref(), Some("running"));
        assert_eq!(span.inputs, Some(json!({"key": "value"})));
    }

    #[test]
    fn span_append_child_invoke_id() {
        let mut span = SpanKind::Agent(TraceAgentSpan::new("trace-1", "invoke-1", None));
        span.append_child_invoke_id("child-1");
        span.append_child_invoke_id("child-2");
        match &span {
            SpanKind::Agent(s) => {
                assert_eq!(s.base.child_invokes_id, Some(vec!["child-1".to_string(), "child-2".to_string()]))
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn span_set_field_outputs() {
        let mut span = Span::new("trace-1", "invoke-1", None);
        span.set_field("outputs", json!("some-output"));
        assert_eq!(span.outputs, Some(json!("some-output")));
    }

    #[test]
    fn span_set_field_error() {
        let mut span = Span::new("trace-1", "invoke-1", None);
        let error = json!({"error_code": 500, "message": "test error"});
        span.set_field("error", error.clone());
        assert_eq!(span.error, Some(error));
    }

    // ---------- TraceAgentSpan ----------

    #[test]
    fn agent_span_construction_with_parent() {
        let span = TraceAgentSpan::new("trace-1", "invoke-1", Some("parent-1"));
        assert_eq!(span.base.trace_id, "trace-1");
        assert_eq!(span.base.invoke_id, "invoke-1");
        assert_eq!(span.base.parent_invoke_id.as_deref(), Some("parent-1"));
    }

    #[test]
    fn agent_span_invoke_type() {
        let mut span = TraceAgentSpan::new("t", "inv", None);
        span.update(&Map::from_iter([("invokeType".to_string(), json!("LLM"))]));
        assert_eq!(span.invoke_type.as_deref(), Some("LLM"));
    }

    #[test]
    fn agent_span_name() {
        let mut span = TraceAgentSpan::new("t", "inv", None);
        span.update(&Map::from_iter([("name".to_string(), json!("TestAgent"))]));
        assert_eq!(span.name.as_deref(), Some("TestAgent"));
    }

    #[test]
    fn agent_span_elapsed_time() {
        let mut span = TraceAgentSpan::new("t", "inv", None);
        span.update(&Map::from_iter([("elapsedTime".to_string(), json!("120ms"))]));
        assert_eq!(span.elapsed_time.as_deref(), Some("120ms"));
    }

    #[test]
    fn agent_span_meta_data() {
        let mut span = TraceAgentSpan::new("t", "inv", None);
        let meta = json!({"class_name": "MockAgent"});
        span.update(&Map::from_iter([("metaData".to_string(), meta.clone())]));
        assert_eq!(span.meta_data, Some(meta));
    }

    // ---------- TraceWorkflowSpan ----------

    #[test]
    fn workflow_span_construction() {
        let span = TraceWorkflowSpan::new("trace-1", "invoke-1", Some("parent-1"), "parentNode");
        assert_eq!(span.base.trace_id, "trace-1");
        assert_eq!(span.base.invoke_id, "invoke-1");
        assert_eq!(span.base.parent_invoke_id.as_deref(), Some("parent-1"));
        assert_eq!(span.parent_node_id.as_deref(), Some("parentNode"));
        assert_eq!(span.execution_id.as_deref(), Some("trace-1"));
    }

    #[test]
    fn workflow_span_component_id() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        span.update(&Map::from_iter([("componentId".to_string(), json!("comp-1"))]));
        assert_eq!(span.component_id.as_deref(), Some("comp-1"));
    }

    #[test]
    fn workflow_span_workflow_info() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        span.update(&Map::from_iter([
            ("workflowId".to_string(), json!("wf-1")),
            ("workflowVersion".to_string(), json!("1.0")),
            ("workflowName".to_string(), json!("test workflow")),
        ]));
        assert_eq!(span.workflow_id.as_deref(), Some("wf-1"));
        assert_eq!(span.workflow_version.as_deref(), Some("1.0"));
        assert_eq!(span.workflow_name.as_deref(), Some("test workflow"));
    }

    #[test]
    fn workflow_span_component_type() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        span.update(&Map::from_iter([("componentType".to_string(), json!("LLMNode"))]));
        assert_eq!(span.component_type.as_deref(), Some("LLMNode"));
    }

    #[test]
    fn workflow_span_loop_info() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        span.update(&Map::from_iter([
            ("loopNodeId".to_string(), json!("loop-1")),
            ("loopIndex".to_string(), json!(3)),
        ]));
        assert_eq!(span.loop_node_id.as_deref(), Some("loop-1"));
        assert_eq!(span.loop_index, Some(3));
    }

    #[test]
    fn workflow_span_append_stream_output() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        assert!(span.stream_outputs.is_none());
        span.append_stream_output(json!({"data": "chunk1"}));
        span.append_stream_output(json!({"data": "chunk2"}));
        assert_eq!(span.stream_outputs.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn workflow_span_append_stream_input() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        assert!(span.stream_inputs.is_none());
        span.append_stream_input(json!({"data": "input1"}));
        assert_eq!(span.stream_inputs.as_ref().unwrap().len(), 1);
    }

    // ---------- SpanManager ----------

    #[test]
    fn create_agent_span_no_parent() {
        let mgr = SpanManager::new("trace-1");
        let span = mgr.create_agent_span(None);
        assert!(!span.base.invoke_id.is_empty());
        assert!(span.base.parent_invoke_id.is_none());
        assert_eq!(span.base.trace_id, "trace-1");
    }

    #[test]
    fn create_agent_span_with_parent() {
        let mgr = SpanManager::new("trace-1");
        let parent = mgr.create_agent_span(None);
        let child = mgr.create_agent_span(Some(&SpanKind::Agent(parent.clone())));
        assert_eq!(child.base.parent_invoke_id, Some(parent.base.invoke_id.clone()));
    }

    #[test]
    fn create_workflow_span() {
        let mgr = SpanManager::new("trace-1");
        let span = mgr.create_workflow_span("node-1", None);
        assert_eq!(span.base.invoke_id, "node-1");
        assert!(span.base.parent_invoke_id.is_none());
    }

    #[test]
    fn get_span_returns_existing() {
        let mgr = SpanManager::new("trace-1");
        mgr.create_workflow_span("node-1", None);
        let retrieved = mgr.get_span("node-1");
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().invoke_id(), "node-1");
    }

    #[test]
    fn get_span_non_existent_returns_none() {
        let mgr = SpanManager::new("trace-1");
        assert!(mgr.get_span("non-existent").is_none());
    }

    #[test]
    fn pop_span_removes() {
        let mgr = SpanManager::new("trace-1");
        mgr.create_workflow_span("node-1", None);
        assert!(mgr.get_span("node-1").is_some());
        mgr.pop_span("node-1");
        assert!(mgr.get_span("node-1").is_none());
    }

    #[test]
    fn get_last_span_returns_last_added() {
        let mgr = SpanManager::new("trace-1");
        mgr.create_workflow_span("node-1", None);
        mgr.create_workflow_span("node-2", None);
        let last = mgr.get_last_span().unwrap();
        assert_eq!(last.invoke_id(), "node-2");
    }

    #[test]
    fn get_last_span_empty_returns_none() {
        let mgr = SpanManager::new("trace-1");
        assert!(mgr.get_last_span().is_none());
    }

    #[test]
    fn update_span_refreshes_record() {
        let mgr = SpanManager::new("trace-1");
        let span = mgr.create_workflow_span("node-1", None);
        let mut data = Map::new();
        data.insert("status".into(), json!("running"));
        mgr.update_span(&mut SpanKind::Workflow(span), &data);
        let retrieved = mgr.get_span("node-1").unwrap();
        assert_eq!(retrieved.status(), Some("running"));
    }

    #[test]
    fn span_manager_with_parent_node_id() {
        let mgr = SpanManager::with_parent("trace-1", "parent-node");
        let span = mgr.create_workflow_span("child-1", None);
        assert_eq!(span.parent_node_id.as_deref(), Some("parent-node"));
    }

    // ---------- Tracer ----------

    #[test]
    fn tracer_initialization() {
        let tracer = Tracer::new();
        assert!(!tracer.trace_id().is_empty());
        assert!(tracer.get_tracer_agent_span_manager().get_last_span().is_none());
    }

    #[test]
    fn tracer_agent_span_manager_creates_agent_span() {
        let tracer = Tracer::new();
        let span = tracer.get_tracer_agent_span_manager().create_agent_span(None);
        assert!(!span.base.invoke_id.is_empty());
    }

    #[test]
    fn tracer_agent_span_parent_child() {
        let tracer = Tracer::new();
        let mgr = tracer.get_tracer_agent_span_manager();
        let parent = mgr.create_agent_span(None);
        let child = mgr.create_agent_span(Some(&SpanKind::Agent(parent.clone())));
        assert_eq!(child.base.parent_invoke_id, Some(parent.base.invoke_id.clone()));
    }

    #[test]
    fn register_workflow_span_manager() {
        let tracer = Tracer::new();
        let cm = Arc::new(CallbackManager::new());
        let swm = Arc::new(StreamWriterManager::new(None));
        tracer.init(Arc::clone(&swm), Arc::clone(&cm));
        tracer.register_workflow_span_manager("parent-node-1");
        let dict: HashMap<String, Arc<SpanManager>> = tracer.get_tracer_workflow_span_manager_dict();
        assert!(dict.contains_key("parent-node-1"));
    }

    #[test]
    fn get_workflow_span_non_existent_returns_none() {
        let tracer = Tracer::new();
        assert!(tracer.get_workflow_span("non-existent", "").is_none());
    }
}
