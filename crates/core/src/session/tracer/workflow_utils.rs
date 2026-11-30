//! Tracer workflow utilities - mirrors Java
//! `com.openjiuwen.core.session.tracer.TracerWorkflowUtils`.
//!
//! Static helpers that build `TracerEvent`s from a session and dispatch them
//! via `Tracer::trigger`. Java builds snake_case kwargs `Map`s and relies on
//! `CallbackManager`'s reflective param-name mapping; Rust builds the typed
//! `WorkflowEvent` variants directly (no kwargs, no name bridging).
//!
//! Depends on a `TraceSession` trait (the minimal session surface these utils
//! touch); the real `BaseSession` / `NodeSession` / `WorkflowSession` impls land
//! in Commit 5. The trait is here, not in `session::session`, because it is
//! tracer-specific (it exposes `tracer()` + the node/workflow identity fields the
//! tracer reads).

use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::session::config::Config;
use crate::session::constants::{INDEX, LOOP_ID};
use crate::session::interrupt::GraphInterrupt;
use crate::session::state::SessionState;
use crate::session::state_traits::State;
use crate::session::tracer::enums::{TraceException, TracerEvent, WorkflowEvent};
use crate::session::tracer::tracer::Tracer;
use crate::session::utils::NESTED_PATH_SPLIT;

/// Minimal session surface the tracer workflow-utils touch (Java
/// `BaseSession` + `NodeSession` + `WorkflowSession` methods used by
/// `TracerWorkflowUtils`). Impl'd by the real session types in Commit 5.
pub trait TraceSession {
    fn tracer(&self) -> Option<&Tracer>;
    fn session_id(&self) -> &str;
    fn config(&self) -> &Config;
    /// Session state. Relaxed from `&SessionState` to `&dyn State` so internal
    /// session types that hold a `WorkflowCommitState` (workflow/node sessions)
    /// can satisfy the trait - they don't own a `SessionState`. Callers query
    /// via `State::get_global(&Value)` (the `&str` inherent method is only on
    /// the concrete `SessionState`).
    fn state(&self) -> &dyn State;
    /// Workflow id (WorkflowSession: its id; NodeSession: parent workflow id).
    fn workflow_id(&self) -> &str;
    /// Executable id (NodeSession: its executable id; WorkflowSession: session id).
    fn executable_id(&self) -> &str {
        self.session_id()
    }
    /// Parent node id (NodeSession: parent; WorkflowSession: "").
    fn parent_id(&self) -> &str {
        ""
    }
    fn node_id(&self) -> Option<&str> {
        None
    }
    fn node_type(&self) -> Option<&str> {
        None
    }
    fn skip_trace(&self) -> bool {
        false
    }
    /// The session's current agent span (AgentSession's root span) - the parent
    /// for decorator-created child spans. `None` for non-AgentSession sessions
    /// (Java's `shouldDecorate` requires the `span()` method exists).
    fn current_span(&self) -> Option<crate::session::tracer::span::SpanKind> {
        None
    }
}

/// Workflow metadata (Java `getWorkflowMetadata`): `{workflow_id,
/// workflow_version, workflow_name}`; version/name filled from the workflow
/// config's `card` if present.
pub fn get_workflow_metadata(session: &dyn TraceSession) -> Map<String, Value> {
    let workflow_id = session.workflow_id().to_string();
    let mut m = Map::new();
    m.insert("workflow_id".into(), Value::String(workflow_id.clone()));
    m.insert("workflow_version".into(), Value::String(String::new()));
    m.insert("workflow_name".into(), Value::String(String::new()));

    if let Some(cfg) = session.config().get_workflow_config(&workflow_id) {
        // Java checks `workflowConfig instanceof WorkflowConfig && getCard() != null`.
        // Rust can't `instanceof`; treat a Value with a `card` object as the
        // WorkflowConfig shape and read version/name off it.
        if let Some(card) = cfg.get("card") {
            if let Some(v) = card.get("version").and_then(|v| v.as_str()) {
                m.insert("workflow_version".into(), Value::String(v.to_string()));
            }
            if let Some(n) = card.get("name").and_then(|v| v.as_str()) {
                m.insert("workflow_name".into(), Value::String(n.to_string()));
            }
        }
    }
    m
}

/// Component metadata (Java `getComponentMetadata`): empty for non-NodeSession;
/// otherwise `{component_id, component_name, component_type, workflow_id}` plus
/// loop state (`loop_node_id` / `loop_index`) when inside a loop.
pub fn get_component_metadata(session: &dyn TraceSession) -> Map<String, Value> {
    let (node_id, node_type) = match (session.node_id(), session.node_type()) {
        (Some(n), Some(t)) => (n, t),
        _ => return Map::new(),
    };
    let mut m = Map::new();
    m.insert("component_id".into(), Value::String(node_id.to_string()));
    m.insert("component_name".into(), Value::String(node_id.to_string()));
    m.insert(
        "component_type".into(),
        Value::String(node_type.to_string()),
    );
    m.insert(
        "workflow_id".into(),
        Value::String(session.workflow_id().to_string()),
    );

    if let Some(loop_id) = session
        .state()
        .get_global(&Value::String(LOOP_ID.to_string()))
    {
        if let Some(id_str) = loop_id.as_str() {
            m.insert("loop_node_id".into(), Value::String(id_str.to_string()));
            let idx_key = format!("{}{}{}", id_str, NESTED_PATH_SPLIT, INDEX);
            if let Some(idx) = session.state().get_global(&Value::String(idx_key)) {
                m.insert("loop_index".into(), idx);
            }
        }
    }
    m
}

fn tracer_of(session: &dyn TraceSession) -> Option<&Tracer> {
    session.tracer()
}

/// `traceWorkflowStart` -> `on_call_start` (root workflow span).
pub fn trace_workflow_start(session: &dyn TraceSession, inputs: Value) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let metadata = get_workflow_metadata(session);
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::CallStart {
        invoke_id: session.workflow_id().to_string(),
        parent_node_id: String::new(),
        metadata,
        inputs,
        need_send: true,
        source_ids: Vec::new(),
    }));
}

/// `traceComponentBegin` -> `on_call_start` (component span).
pub fn trace_component_begin(session: &dyn TraceSession, source_ids: Vec<String>) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let metadata = get_component_metadata(session);
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::CallStart {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        metadata,
        inputs: Value::Null,
        need_send: false,
        source_ids,
    }));
}

/// `traceComponentInputs` -> `on_pre_invoke`.
pub fn trace_component_inputs(session: &dyn TraceSession, inputs: Value, send: bool) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let component_metadata = get_component_metadata(session);
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::PreInvoke {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        inputs,
        component_metadata,
        need_send: send,
    }));
}

/// `traceComponentStreamInput` -> `on_pre_stream` (skips `String` chunks, Java parity).
pub fn trace_component_stream_input(session: &dyn TraceSession, chunk: Value, send: bool) {
    if chunk.is_string() {
        return;
    }
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::PreStream {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        chunk,
        need_send: send,
    }));
}

/// `traceComponentOutputs` -> `on_post_invoke`.
pub fn trace_component_outputs(session: &dyn TraceSession, outputs: Value) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::PostInvoke {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        outputs,
        inputs: Value::Null,
    }));
}

/// `traceComponentStreamOutput` -> `on_post_stream` (skips `String` chunks).
pub fn trace_component_stream_output(session: &dyn TraceSession, chunk: Value) {
    if chunk.is_string() {
        return;
    }
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::PostStream {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        chunk,
    }));
}

/// `traceWorkflowDone` -> `on_call_done` (root workflow span).
pub fn trace_workflow_done(session: &dyn TraceSession, outputs: Value) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::CallDone {
        invoke_id: session.workflow_id().to_string(),
        parent_node_id: String::new(),
        outputs,
    }));
}

/// `traceComponentDone` -> `on_call_done`; pops the span when inside a loop
/// (Java parity: `state.getGlobal(LOOP_ID) != null` -> `popWorkflowSpan`).
pub fn trace_component_done(session: &dyn TraceSession) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let invoke_id = session.executable_id().to_string();
    let parent_node_id = session.parent_id().to_string();
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::CallDone {
        invoke_id: invoke_id.clone(),
        parent_node_id: parent_node_id.clone(),
        outputs: Value::Null,
    }));
    if session
        .state()
        .get_global(&Value::String(LOOP_ID.to_string()))
        .is_some()
    {
        tracer.pop_workflow_span(&invoke_id, &parent_node_id);
    }
}

/// `trace` -> `on_invoke` (records arbitrary invoke data).
pub fn trace(session: &dyn TraceSession, data: Value) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::Invoke {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        on_invoke_data: Some(data),
        exception: None,
    }));
}

/// `traceError` -> `on_invoke` with an exception (Java throws on null error;
/// `BaseError` is non-nullable in Rust so the check is structural).
pub fn trace_error(session: &dyn TraceSession, error: BaseError) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::Invoke {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        on_invoke_data: None,
        exception: Some(TraceException::Error(error)),
    }));
}

/// `traceError` with a `GraphInterrupt` — the interrupt twin of
/// [`trace_error`]. Python's single `trace_error(session, error)` accepts any
/// `Exception`, and the graph vertex's `__call__` hands it `GraphInterrupt`
/// (an `Exception` subclass) on the interrupt path; the handler then records
/// an INTERRUPTED span instead of an error (Java's
/// `exception instanceof GraphInterrupt` branch).
pub fn trace_interrupt(session: &dyn TraceSession, interrupt: &GraphInterrupt) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::Invoke {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        on_invoke_data: None,
        exception: Some(TraceException::GraphInterrupt(interrupt.clone())),
    }));
}

/// `traceComponentInteractiveInputs` -> `on_interact`.
pub fn trace_component_interactive_inputs(session: &dyn TraceSession, inputs: Value, send: bool) {
    let tracer = match tracer_of(session) {
        Some(t) => t,
        None => return,
    };
    let component_metadata = get_component_metadata(session);
    let _ = tracer.trigger(&TracerEvent::Workflow(WorkflowEvent::Interact {
        invoke_id: session.executable_id().to_string(),
        parent_node_id: session.parent_id().to_string(),
        inputs,
        component_metadata,
        need_send: send,
    }));
}

/// `registerWorkflowSpanManager` -> `Tracer.registerWorkflowSpanManager(executableId)`.
pub fn register_workflow_span_manager(session: &dyn TraceSession) {
    if let Some(tracer) = tracer_of(session) {
        tracer.register_workflow_span_manager(session.executable_id());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::build_error;
    use crate::session::callback::CallbackManager;
    use crate::session::config::Config;
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::span::SpanKind;
    use serde_json::json;
    use std::sync::Arc;

    /// Test session: a NodeSession-like stub with a workflow_id, node identity,
    /// and loop state. The tracer is wired to a real SWM + CM.
    struct TestNodeSession {
        session_id: String,
        workflow_id: String,
        node_id: String,
        node_type: String,
        executable_id: String,
        parent_id: String,
        config: Config,
        state: SessionState,
        tracer: Tracer,
    }

    impl TraceSession for TestNodeSession {
        fn tracer(&self) -> Option<&Tracer> {
            Some(&self.tracer)
        }
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn config(&self) -> &Config {
            &self.config
        }
        fn state(&self) -> &dyn State {
            &self.state
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
        fn executable_id(&self) -> &str {
            &self.executable_id
        }
        fn parent_id(&self) -> &str {
            &self.parent_id
        }
        fn node_id(&self) -> Option<&str> {
            Some(&self.node_id)
        }
        fn node_type(&self) -> Option<&str> {
            Some(&self.node_type)
        }
    }

    fn make_session() -> TestNodeSession {
        let cm = Arc::new(CallbackManager::new());
        let swm = Arc::new(StreamWriterManager::new(None));
        let tracer = Tracer::new();
        tracer.init(Arc::clone(&swm), Arc::clone(&cm));
        tracer.register_workflow_span_manager("parent-1");
        // seed loop state
        let state = SessionState::new();
        let mut g = std::collections::HashMap::new();
        g.insert(LOOP_ID.to_string(), json!("loop-A"));
        g.insert(format!("loop-A{}{}", NESTED_PATH_SPLIT, INDEX), json!(2));
        state.update_global(&g);
        TestNodeSession {
            session_id: "sess-1".into(),
            workflow_id: "wf-1".into(),
            node_id: "node-9".into(),
            node_type: "llm".into(),
            executable_id: "node-9".into(),
            parent_id: "parent-1".into(),
            config: Config::new(),
            state,
            tracer,
        }
    }

    #[test]
    fn get_component_metadata_node_session_with_loop() {
        let s = make_session();
        let m = get_component_metadata(&s);
        assert_eq!(m["component_id"], "node-9");
        assert_eq!(m["component_name"], "node-9");
        assert_eq!(m["component_type"], "llm");
        assert_eq!(m["workflow_id"], "wf-1");
        assert_eq!(m["loop_node_id"], "loop-A");
        assert_eq!(m["loop_index"], 2);
    }

    #[test]
    fn get_workflow_metadata_reads_card_version_name() {
        let mut s = make_session();
        s.config
            .add_workflow_config(
                "wf-1",
                json!({"card": {"version": "v3", "name": "MyFlow"}, "spec": {}}),
            )
            .unwrap();
        let m = get_workflow_metadata(&s);
        assert_eq!(m["workflow_id"], "wf-1");
        assert_eq!(m["workflow_version"], "v3");
        assert_eq!(m["workflow_name"], "MyFlow");
    }

    #[test]
    fn trace_component_begin_then_done_creates_and_closes_span() {
        let s = make_session();
        trace_component_begin(&s, vec!["src-1".into()]);
        // span exists under executable_id, parent_node_id = parent-1
        let span = s.tracer.get_workflow_span("node-9", "parent-1").unwrap();
        assert_eq!(span.component_id.as_deref(), Some("node-9"));
        assert_eq!(span.source_ids.as_deref(), Some(&["src-1".to_string()][..]));

        trace_component_done(&s);
        // loop state present -> span popped
        assert!(s.tracer.get_workflow_span("node-9", "parent-1").is_none());
    }

    #[test]
    fn trace_workflow_start_and_done_root_span() {
        let s = make_session();
        trace_workflow_start(&s, json!({"in": 1}));
        let span = s.tracer.get_workflow_span("wf-1", "").unwrap();
        assert!(span.base.start_time.is_some());
        assert_eq!(span.workflow_id.as_deref(), Some("wf-1"));

        trace_workflow_done(&s, json!({"out": 2}));
        let span = s.tracer.get_workflow_span("wf-1", "").unwrap();
        assert_eq!(span.base.outputs.as_ref().unwrap()["out"], json!(2));
        assert_eq!(span.base.status.as_deref(), Some("finish"));
    }

    #[test]
    fn trace_error_records_exception() {
        let s = make_session();
        trace_component_begin(&s, vec![]);
        trace_error(
            &s,
            build_error(crate::common::exception::StatusCode::SessionError, "test"),
        );
        let span = s.tracer.get_workflow_span("node-9", "parent-1").unwrap();
        assert!(span.base.error.is_some());
        assert_eq!(span.base.status.as_deref(), Some("error"));
    }

    #[test]
    fn trace_interrupt_records_interrupted_not_error() {
        // Python's trace_error accepts GraphInterrupt; the handler marks the
        // span INTERRUPTED rather than recording an error.
        let s = make_session();
        trace_component_begin(&s, vec![]);
        let gi = GraphInterrupt::with_value(crate::graph::error::Interrupt::new(
            serde_json::json!("wait_user_inputs"),
        ));
        trace_interrupt(&s, &gi);
        let span = s.tracer.get_workflow_span("node-9", "parent-1").unwrap();
        assert!(span.base.error.is_none());
        assert_eq!(span.base.status.as_deref(), Some("interrupted"));
    }

    #[test]
    fn trace_component_stream_input_skips_string_chunks() {
        let s = make_session();
        trace_component_begin(&s, vec![]);
        // String chunk -> skipped (no stream_inputs append)
        trace_component_stream_input(&s, json!("a-string"), true);
        let span = s.tracer.get_workflow_span("node-9", "parent-1").unwrap();
        assert!(span.stream_inputs.is_none() || span.stream_inputs.as_ref().unwrap().is_empty());
        // Object chunk -> appended
        trace_component_stream_input(&s, json!({"token": "x"}), true);
        let span = s.tracer.get_workflow_span("node-9", "parent-1").unwrap();
        assert_eq!(span.stream_inputs.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn no_tracer_is_silent_noop() {
        // A session with tracer=None: all utils return silently.
        struct NoTracerSession {
            config: Config,
            state: SessionState,
        }
        impl TraceSession for NoTracerSession {
            fn tracer(&self) -> Option<&Tracer> {
                None
            }
            fn session_id(&self) -> &str {
                "x"
            }
            fn config(&self) -> &Config {
                &self.config
            }
            fn state(&self) -> &dyn State {
                &self.state
            }
            fn workflow_id(&self) -> &str {
                "wf"
            }
            fn node_id(&self) -> Option<&str> {
                Some("n")
            }
            fn node_type(&self) -> Option<&str> {
                Some("t")
            }
        }
        let s = NoTracerSession {
            config: Config::new(),
            state: SessionState::new(),
        };
        // None of these should panic:
        trace_workflow_start(&s, json!({}));
        trace_component_begin(&s, vec![]);
        trace_error(
            &s,
            build_error(crate::common::exception::StatusCode::SessionError, "test"),
        );
        trace_component_done(&s);
    }
}
