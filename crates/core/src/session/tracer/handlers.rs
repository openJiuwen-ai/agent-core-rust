//! Tracer handlers - mirrors Java `com.openjiuwen.core.session.tracer.{TraceBaseHandler,
//! TraceAgentHandler, TraceWorkflowHandler}`.
//!
//! Composition (not inheritance): `TraceAgentHandler` / `TraceWorkflowHandler`
//! hold a `TraceHandlerBase` (the shared stream-writer + span-manager handle +
//! emit/status helpers). Java's `TraceBaseHandler extends BaseHandler` abstract
//! class becomes the `TraceHandlerBase` struct + free functions; the per-handler
//! `formatData` status logic lives in each handler's `send_data`.
//!
//! Dispatch (Java's reflected `on_*` methods) is replaced by `handle(&TracerEvent)`
//! matching on the typed event enum. The 22 agent methods collapse to 4
//! `AgentEvent` variants carrying an `InvokeType`; the 8 workflow methods map
//! 1:1 to `WorkflowEvent` variants.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::session::callback::Handler;
use crate::session::stream::TraceSchema;
use crate::session::stream_emitter::StreamWriter;
use crate::session::tracer::enums::{
    AgentEvent, NodeStatus, TraceException, TracerEvent, TracerHandlerName, WorkflowEvent,
};
use crate::session::tracer::span::{SpanKind, TraceAgentSpan, TraceWorkflowSpan};
use crate::session::tracer::span_manager::SpanManager;

/// Epoch millis (Java's `LocalDateTime.now()` -> `chrono`-free epoch).
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Elapsed-time formatting (Java `TraceBaseHandler.getElapsedTime`):
/// `""` if either bound missing, `"<ms>ms"` under 1s, else `"<s>.2f>s`.
pub fn get_elapsed_time(start: Option<i64>, end: Option<i64>) -> String {
    match (start, end) {
        (Some(s), Some(e)) => {
            let ms = e - s;
            if ms < 1000 {
                format!("{}ms", ms)
            } else {
                format!("{:.2}s", ms as f64 / 1000.0)
            }
        }
        _ => String::new(),
    }
}

/// Span lifecycle status decision tree (Java `TraceBaseHandler.getNodeStatus`).
pub fn get_node_status(span: &SpanKind) -> NodeStatus {
    if span.error().is_some() {
        NodeStatus::Error
    } else if span.on_invoke_data().map_or(false, |d| !d.is_empty()) {
        if span.end_time().is_some() {
            NodeStatus::Finish
        } else {
            NodeStatus::Running
        }
    } else if span.end_time().is_some() {
        NodeStatus::Finish
    } else {
        NodeStatus::Start
    }
}

/// Shared handler state (Java `TraceBaseHandler`'s `streamWriter` + `spanManager`).
pub struct TraceHandlerBase {
    stream_writer: Option<StreamWriter>,
    span_manager: Arc<SpanManager>,
}

impl TraceHandlerBase {
    pub fn new(stream_writer: Option<StreamWriter>, span_manager: Arc<SpanManager>) -> Self {
        Self {
            stream_writer,
            span_manager,
        }
    }

    pub fn stream_writer(&self) -> Option<&StreamWriter> {
        self.stream_writer.as_ref()
    }

    pub fn span_manager(&self) -> &Arc<SpanManager> {
        &self.span_manager
    }

    /// Emit a snapshot of `span` as a `TraceSchema` frame (Java
    /// `sendData(span.snapshot())` -> `emitStreamWriter(formatData(span))`).
    /// `format` sets the status on the snapshot (per-handler: agent always sets
    /// it; workflow preserves `INTERRUPTED`). The statused snapshot is then
    /// persisted back to the registry - Java mutates the live stored span object
    /// in place (so the stored span carries `status`), which we mirror by
    /// overwriting the stored entry with the snapshot. This runs even without a
    /// writer so the stored span reflects the last derived status; the frame is
    /// only built/written when a writer is attached. No-op without a span.
    fn send_data_with(
        &self,
        event_name: &str,
        span: Option<&SpanKind>,
        format: impl FnOnce(&mut SpanKind),
    ) {
        let span = match span {
            Some(s) => s,
            None => return,
        };
        let mut snapshot = span.clone();
        format(&mut snapshot);
        // Persist the statused snapshot (Java mutates the stored span in place).
        self.span_manager
            .refresh_span_record(snapshot.invoke_id(), &snapshot);
        if let Some(writer) = &self.stream_writer {
            let payload = serde_json::to_value(&snapshot).unwrap_or(Value::Null);
            let frame = TraceSchema::new(event_name, payload).into_output();
            // Java's `streamWriter.write` is synchronous; mirror with `write_sync`.
            let _ = writer.write_sync(frame);
        }
    }
}

// ---- TraceAgentHandler ----

/// Agent-span handler (Java `TraceAgentHandler`). Registered as `"tracer_agent"`.
pub struct TraceAgentHandler {
    base: TraceHandlerBase,
}

impl TraceAgentHandler {
    pub fn new(stream_writer: Option<StreamWriter>, span_manager: Arc<SpanManager>) -> Self {
        Self {
            base: TraceHandlerBase::new(stream_writer, span_manager),
        }
    }

    pub fn span_manager(&self) -> &Arc<SpanManager> {
        self.base.span_manager()
    }

    /// Get an existing agent span by id, or create one parented to the last span
    /// (Java `getTracerAgentSpan`).
    pub fn get_tracer_agent_span(&self, invoke_id: Option<&str>) -> TraceAgentSpan {
        self.base.span_manager.get_or_create_agent_span(invoke_id)
    }

    fn send_data(&self, span: Option<&SpanKind>) {
        self.base
            .send_data_with(TracerHandlerName::TraceAgent.value(), span, |snap| {
                snap.set_status(get_node_status(snap).value())
            });
    }

    /// `on_<type>_start` (Java `updateStartTraceData`): start_time / invoke_type /
    /// inputs / name / meta_data.
    fn update_start(
        &self,
        span: &mut TraceAgentSpan,
        invoke_type: &str,
        inputs: Value,
        instance_info: Option<&Map<String, Value>>,
    ) {
        span.base.start_time = Some(now_millis());
        span.invoke_type = Some(invoke_type.to_string());
        span.base.inputs = Some(inputs);
        if let Some(info) = instance_info {
            if let Some(cn) = info.get("class_name").and_then(|v| v.as_str()) {
                span.name = Some(cn.to_string());
            }
            span.meta_data = Some(Value::Object(info.clone()));
        }
        self.base
            .span_manager
            .store_span(&SpanKind::Agent(span.clone()));
    }

    /// `on_<type>_end` (Java `updateEndTraceData`): end_time / outputs / elapsed.
    fn update_end(&self, span: &mut TraceAgentSpan, outputs: Value) {
        let now = now_millis();
        span.base.end_time = Some(now);
        span.base.outputs = Some(outputs);
        span.elapsed_time = Some(get_elapsed_time(span.base.start_time, Some(now)));
        self.base
            .span_manager
            .store_span(&SpanKind::Agent(span.clone()));
    }

    /// `on_<type>_error` (Java `updateErrorTraceData`): end_time / error / elapsed.
    fn update_error(&self, span: &mut TraceAgentSpan, error: Value) {
        let now = now_millis();
        span.base.end_time = Some(now);
        span.base.error = Some(error);
        span.elapsed_time = Some(get_elapsed_time(span.base.start_time, Some(now)));
        self.base
            .span_manager
            .store_span(&SpanKind::Agent(span.clone()));
    }

    /// `on_llm_request` (Java `updateRunningTraceData`): append running data to
    /// `on_invoke_data`.
    fn update_running(&self, span: &mut TraceAgentSpan, data: &Map<String, Value>) {
        let list = span.base.on_invoke_data.get_or_insert_with(Vec::new);
        list.push(Value::Object(data.clone()));
        self.base
            .span_manager
            .store_span(&SpanKind::Agent(span.clone()));
    }
}

impl Handler for TraceAgentHandler {
    fn event_name(&self) -> &str {
        TracerHandlerName::TraceAgent.value()
    }

    fn handle(&self, event: &TracerEvent) -> Result<(), BaseError> {
        let agent_event = match event {
            TracerEvent::Agent(a) => a,
            _ => {
                return Err(build_error_with_kv(
                    StatusCode::TracerAgentTraceError,
                    "",
                    &[(
                        "reason",
                        Value::String("non-agent event routed to agent handler".into()),
                    )],
                ))
            }
        };
        match agent_event {
            AgentEvent::Start {
                invoke_type,
                invoke_id,
                inputs,
                instance_info,
            } => {
                let mut span = self.get_tracer_agent_span(Some(invoke_id));
                self.update_start(
                    &mut span,
                    invoke_type.value(),
                    inputs.clone(),
                    instance_info.as_ref(),
                );
                self.send_data(Some(&SpanKind::Agent(span)));
            }
            AgentEvent::End {
                invoke_id, outputs, ..
            } => {
                let mut span = self.get_tracer_agent_span(Some(invoke_id));
                self.update_end(&mut span, outputs.clone());
                self.send_data(Some(&SpanKind::Agent(span)));
            }
            AgentEvent::Error {
                invoke_id, error, ..
            } => {
                let mut span = self.get_tracer_agent_span(Some(invoke_id));
                self.update_error(&mut span, error.clone());
                self.send_data(Some(&SpanKind::Agent(span)));
            }
            AgentEvent::Running { invoke_id, data } => {
                let mut span = self.get_tracer_agent_span(Some(invoke_id));
                self.update_running(&mut span, data);
                self.send_data(Some(&SpanKind::Agent(span)));
            }
        }
        Ok(())
    }
}

// ---- TraceWorkflowHandler ----

/// Workflow-span handler (Java `TraceWorkflowHandler`). Registered as
/// `"tracer_workflow"` (root) or `"tracer_workflow.<parent_node_id>"` (per-node).
pub struct TraceWorkflowHandler {
    base: TraceHandlerBase,
}

impl TraceWorkflowHandler {
    pub fn new(stream_writer: Option<StreamWriter>, span_manager: Arc<SpanManager>) -> Self {
        Self {
            base: TraceHandlerBase::new(stream_writer, span_manager),
        }
    }

    pub fn span_manager(&self) -> &Arc<SpanManager> {
        self.base.span_manager()
    }

    /// Get an existing workflow span by id, or create one parented to the last
    /// span (Java `getTracerWorkflowSpan`).
    pub fn get_tracer_workflow_span(&self, invoke_id: &str) -> TraceWorkflowSpan {
        self.base
            .span_manager
            .get_or_create_workflow_span(invoke_id)
    }

    fn send_data(&self, event_name: &str, span: Option<&SpanKind>) {
        // Workflow `formatData` preserves an explicit INTERRUPTED status (set in
        // `on_invoke` for GraphInterrupt); otherwise set the computed node status.
        self.base.send_data_with(event_name, span, |snap| {
            if snap.status() != Some(NodeStatus::Interrupted.value()) {
                snap.set_status(get_node_status(snap).value());
            }
        });
    }

    fn event_name_for(&self, parent_node_id: &str) -> String {
        // `workflow_handler_key` returns "tracer_workflow" for the root (empty
        // parent_node_id) and "tracer_workflow.<id>" otherwise - matching Java's
        // `Tracer.trigger` key derivation.
        crate::session::tracer::enums::workflow_handler_key(parent_node_id)
    }
}

impl Handler for TraceWorkflowHandler {
    fn event_name(&self) -> &str {
        // The base registration name; per-node frames carry the suffixed key via
        // `event_name_for` (the `type` field in the emitted TraceSchema).
        TracerHandlerName::TracerWorkflow.value()
    }

    fn handle(&self, event: &TracerEvent) -> Result<(), BaseError> {
        let wf_event = match event {
            TracerEvent::Workflow(w) => w,
            _ => {
                return Err(build_error_with_kv(
                    StatusCode::TracerWorkflowTraceError,
                    "",
                    &[(
                        "reason",
                        Value::String("non-workflow event routed to workflow handler".into()),
                    )],
                ))
            }
        };
        let invoke_id = wf_event.invoke_id().to_string();
        let parent_node_id = wf_event.parent_node_id();
        let event_name = self.event_name_for(&parent_node_id);

        match wf_event {
            WorkflowEvent::CallStart {
                metadata,
                inputs,
                need_send,
                source_ids,
                ..
            } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                span.base.start_time = Some(now_millis());
                span.base.on_invoke_data = Some(Vec::new());
                span.base.inputs = Some(inputs.clone());
                span.base.outputs = None;
                span.stream_outputs = Some(Vec::new());
                span.source_ids = Some(source_ids.clone());
                // spread metadata (workflow_id / workflow_version / etc.) onto fields:
                span.update(metadata);
                self.base
                    .span_manager
                    .store_span(&SpanKind::Workflow(span.clone()));
                if *need_send {
                    self.send_data(&event_name, Some(&SpanKind::Workflow(span)));
                }
            }
            WorkflowEvent::PreInvoke {
                inputs,
                component_metadata,
                need_send,
                ..
            } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                span.base.inputs = Some(inputs.clone());
                span.update(component_metadata);
                self.base
                    .span_manager
                    .store_span(&SpanKind::Workflow(span.clone()));
                if *need_send {
                    self.send_data(&event_name, Some(&SpanKind::Workflow(span)));
                }
            }
            WorkflowEvent::PreStream {
                chunk, need_send, ..
            } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                if chunk.is_object() {
                    span.append_stream_input(chunk.clone());
                }
                self.base
                    .span_manager
                    .store_span(&SpanKind::Workflow(span.clone()));
                if *need_send {
                    self.send_data(&event_name, Some(&SpanKind::Workflow(span)));
                }
            }
            WorkflowEvent::Invoke {
                on_invoke_data,
                exception,
                ..
            } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                match exception {
                    Some(TraceException::GraphInterrupt(_)) => {
                        span.base.end_time = Some(now_millis());
                        span.base.status = Some(NodeStatus::Interrupted.value().to_string());
                        if let (Some(d), Some(list)) =
                            (on_invoke_data, span.base.on_invoke_data.as_mut())
                        {
                            list.push(d.clone());
                        }
                    }
                    Some(exc) => {
                        span.base.end_time = Some(now_millis());
                        let mut err = Map::new();
                        err.insert("message".into(), Value::String(exc.message()));
                        span.base.error = Some(Value::Object(err));
                        if let (Some(d), Some(list)) =
                            (on_invoke_data, span.base.on_invoke_data.as_mut())
                        {
                            list.push(d.clone());
                        }
                    }
                    None => {
                        let list = span.base.on_invoke_data.get_or_insert_with(Vec::new);
                        if let Some(d) = on_invoke_data {
                            list.push(d.clone());
                        }
                    }
                }
                self.base
                    .span_manager
                    .store_span(&SpanKind::Workflow(span.clone()));
                self.send_data(&event_name, Some(&SpanKind::Workflow(span)));
            }
            WorkflowEvent::Interact {
                inputs,
                component_metadata,
                need_send,
                ..
            } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                span.interactive_inputs = Some(inputs.clone());
                span.update(component_metadata);
                self.base
                    .span_manager
                    .store_span(&SpanKind::Workflow(span.clone()));
                if *need_send {
                    self.send_data(&event_name, Some(&SpanKind::Workflow(span)));
                }
            }
            WorkflowEvent::PostStream { chunk, .. } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                span.append_stream_output(chunk.clone());
                self.base.span_manager.store_span(&SpanKind::Workflow(span));
            }
            WorkflowEvent::PostInvoke { outputs, .. } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                span.base.outputs = Some(outputs.clone());
                self.base.span_manager.store_span(&SpanKind::Workflow(span));
            }
            WorkflowEvent::CallDone { outputs, .. } => {
                let mut span = self.get_tracer_workflow_span(&invoke_id);
                span.base.end_time = Some(now_millis());
                if !outputs.is_null() {
                    span.base.outputs = Some(outputs.clone());
                }
                // Java's `TraceWorkflowSpan.setField` has no `elapsed_time` case
                // (it's TraceAgentSpan-only), so on_call_done's elapsed_time is
                // silently dropped - preserved here by not assigning it.
                self.base
                    .span_manager
                    .store_span(&SpanKind::Workflow(span.clone()));
                self.send_data(&event_name, Some(&SpanKind::Workflow(span)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::build_error;
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::enums::InvokeType;
    use crate::session::tracer::span_manager::SpanManager;
    use serde_json::json;

    fn agent_handler() -> (TraceAgentHandler, Arc<SpanManager>) {
        let mgr = Arc::new(SpanManager::new("trace-test"));
        let h = TraceAgentHandler::new(None, Arc::clone(&mgr));
        (h, mgr)
    }

    #[test]
    fn agent_start_end_sets_fields_and_status() {
        let (h, mgr) = agent_handler();
        // root span so get_or_create parents correctly
        let _root = mgr.create_agent_span(None);

        h.handle(&TracerEvent::Agent(AgentEvent::Start {
            invoke_type: InvokeType::Llm,
            invoke_id: "inv-1".into(),
            inputs: json!({"q": "hi"}),
            instance_info: Some({
                let mut m = Map::new();
                m.insert("class_name".into(), json!("DashScope"));
                m
            }),
        }))
        .unwrap();

        let span = mgr.get_span("inv-1").unwrap();
        match span {
            SpanKind::Agent(s) => {
                assert_eq!(s.invoke_type.as_deref(), Some("llm"));
                assert_eq!(s.name.as_deref(), Some("DashScope"));
                assert!(s.base.start_time.is_some());
                assert_eq!(s.base.inputs.as_ref().unwrap()["q"], "hi");
                assert_eq!(s.base.status.as_deref(), Some("start")); // no end_time, no error, no on_invoke_data
            }
            _ => unreachable!(),
        }

        h.handle(&TracerEvent::Agent(AgentEvent::End {
            invoke_type: InvokeType::Llm,
            invoke_id: "inv-1".into(),
            outputs: json!({"a": "answer"}),
        }))
        .unwrap();
        match mgr.get_span("inv-1").unwrap() {
            SpanKind::Agent(s) => {
                assert!(s.base.end_time.is_some());
                assert_eq!(s.base.outputs.as_ref().unwrap()["a"], "answer");
                assert!(s.elapsed_time.is_some());
                assert_eq!(s.base.status.as_deref(), Some("finish"));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn agent_error_sets_error_status() {
        let (h, mgr) = agent_handler();
        let _root = mgr.create_agent_span(None);
        h.handle(&TracerEvent::Agent(AgentEvent::Start {
            invoke_type: InvokeType::Chain,
            invoke_id: "inv-2".into(),
            inputs: json!({}),
            instance_info: None,
        }))
        .unwrap();
        h.handle(&TracerEvent::Agent(AgentEvent::Error {
            invoke_type: InvokeType::Chain,
            invoke_id: "inv-2".into(),
            error: json!({"message": "boom"}),
        }))
        .unwrap();
        match mgr.get_span("inv-2").unwrap() {
            SpanKind::Agent(s) => {
                assert_eq!(s.base.error.as_ref().unwrap()["message"], "boom");
                assert_eq!(s.base.status.as_deref(), Some("error"));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn agent_running_appends_on_invoke_data() {
        let (h, mgr) = agent_handler();
        let _root = mgr.create_agent_span(None);
        h.handle(&TracerEvent::Agent(AgentEvent::Running {
            invoke_id: "inv-3".into(),
            data: {
                let mut m = Map::new();
                m.insert("token".into(), json!("foo"));
                m
            },
        }))
        .unwrap();
        match mgr.get_span("inv-3").unwrap() {
            SpanKind::Agent(s) => {
                assert_eq!(s.base.on_invoke_data.as_ref().unwrap().len(), 1);
                // status with non-empty on_invoke_data + no end_time -> running
                assert_eq!(s.base.status.as_deref(), Some("running"));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn agent_handler_rejects_workflow_event() {
        let (h, _mgr) = agent_handler();
        let evt = TracerEvent::Workflow(WorkflowEvent::CallDone {
            invoke_id: "x".into(),
            parent_node_id: "".into(),
            outputs: Value::Null,
        });
        let err = h.handle(&evt).unwrap_err();
        assert_eq!(err.status(), StatusCode::TracerAgentTraceError);
    }

    #[test]
    fn workflow_call_start_to_done_lifecycle() {
        let mgr = Arc::new(SpanManager::with_parent("trace-wf", "node-1"));
        let h = TraceWorkflowHandler::new(None, Arc::clone(&mgr));

        let mut meta = Map::new();
        meta.insert("workflow_id".into(), json!("wf-1"));
        meta.insert("workflow_name".into(), json!("MyFlow"));
        h.handle(&TracerEvent::Workflow(WorkflowEvent::CallStart {
            invoke_id: "wf-inv".into(),
            parent_node_id: "node-1".into(),
            metadata: meta,
            inputs: json!({"in": 1}),
            need_send: false,
            source_ids: vec!["s1".into()],
        }))
        .unwrap();

        match mgr.get_span("wf-inv").unwrap() {
            SpanKind::Workflow(s) => {
                assert_eq!(s.workflow_id.as_deref(), Some("wf-1"));
                assert_eq!(s.workflow_name.as_deref(), Some("MyFlow"));
                assert_eq!(s.source_ids.as_deref(), Some(&["s1".to_string()][..]));
                assert!(s.base.start_time.is_some());
                assert_eq!(s.base.status, None); // need_send=false -> not emitted, status not set
            }
            _ => unreachable!(),
        }

        h.handle(&TracerEvent::Workflow(WorkflowEvent::CallDone {
            invoke_id: "wf-inv".into(),
            parent_node_id: "node-1".into(),
            outputs: json!({"out": 2}),
        }))
        .unwrap();
        match mgr.get_span("wf-inv").unwrap() {
            SpanKind::Workflow(s) => {
                assert!(s.base.end_time.is_some());
                assert_eq!(s.base.outputs.as_ref().unwrap()["out"], json!(2));
                assert_eq!(s.base.status.as_deref(), Some("finish"));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn workflow_invoke_graph_interrupt_sets_interrupted_status() {
        let mgr = Arc::new(SpanManager::with_parent("trace-wf", "n"));
        let h = TraceWorkflowHandler::new(None, Arc::clone(&mgr));
        use crate::graph::GraphInterrupt;

        h.handle(&TracerEvent::Workflow(WorkflowEvent::Invoke {
            invoke_id: "wf-i".into(),
            parent_node_id: "n".into(),
            on_invoke_data: None,
            exception: Some(TraceException::GraphInterrupt(GraphInterrupt::new())),
        }))
        .unwrap();
        match mgr.get_span("wf-i").unwrap() {
            SpanKind::Workflow(s) => {
                assert_eq!(s.base.status.as_deref(), Some("interrupted"));
                assert!(s.base.error.is_none()); // GraphInterrupt records no error map
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn workflow_invoke_error_records_message() {
        let mgr = Arc::new(SpanManager::with_parent("trace-wf", "n"));
        let h = TraceWorkflowHandler::new(None, Arc::clone(&mgr));
        let err = build_error(StatusCode::SessionError, "test");
        h.handle(&TracerEvent::Workflow(WorkflowEvent::Invoke {
            invoke_id: "wf-e".into(),
            parent_node_id: "n".into(),
            on_invoke_data: None,
            exception: Some(TraceException::Error(err)),
        }))
        .unwrap();
        match mgr.get_span("wf-e").unwrap() {
            SpanKind::Workflow(s) => {
                assert!(s.base.error.is_some());
                assert_eq!(s.base.status.as_deref(), Some("error"));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn workflow_post_stream_appends_output_no_emit() {
        let mgr = Arc::new(SpanManager::with_parent("trace-wf", "n"));
        let h = TraceWorkflowHandler::new(None, Arc::clone(&mgr));
        h.handle(&TracerEvent::Workflow(WorkflowEvent::CallStart {
            invoke_id: "wf-ps".into(),
            parent_node_id: "n".into(),
            metadata: Map::new(),
            inputs: json!({}),
            need_send: false,
            source_ids: vec![],
        }))
        .unwrap();
        h.handle(&TracerEvent::Workflow(WorkflowEvent::PostStream {
            invoke_id: "wf-ps".into(),
            parent_node_id: "n".into(),
            chunk: json!("chunk-1"),
        }))
        .unwrap();
        match mgr.get_span("wf-ps").unwrap() {
            SpanKind::Workflow(s) => {
                assert_eq!(s.stream_outputs.as_ref().unwrap(), &vec![json!("chunk-1")]);
                assert_eq!(s.base.status, None); // PostStream never emits
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn get_elapsed_time_formatting() {
        assert_eq!(get_elapsed_time(None, Some(0)), "");
        assert_eq!(get_elapsed_time(Some(1000), None), "");
        assert_eq!(get_elapsed_time(Some(1000), Some(1100)), "100ms");
        assert_eq!(get_elapsed_time(Some(0), Some(1500)), "1.50s");
    }

    #[test]
    fn get_node_status_decision_tree() {
        let mut s = TraceAgentSpan::new("t", "i", None);
        // no data -> start
        assert_eq!(
            get_node_status(&SpanKind::Agent(s.clone())),
            NodeStatus::Start
        );
        // end_time set -> finish
        s.base.end_time = Some(1);
        assert_eq!(
            get_node_status(&SpanKind::Agent(s.clone())),
            NodeStatus::Finish
        );
        // error set -> error (wins)
        s.base.error = Some(json!({"message": "x"}));
        assert_eq!(
            get_node_status(&SpanKind::Agent(s.clone())),
            NodeStatus::Error
        );
        // on_invoke_data non-empty, no end_time -> running
        s.base.error = None;
        s.base.end_time = None;
        s.base.on_invoke_data = Some(vec![json!({})]);
        assert_eq!(
            get_node_status(&SpanKind::Agent(s.clone())),
            NodeStatus::Running
        );
        // on_invoke_data non-empty + end_time -> finish
        s.base.end_time = Some(1);
        assert_eq!(get_node_status(&SpanKind::Agent(s)), NodeStatus::Finish);
    }

    #[test]
    fn send_data_emits_trace_frame_via_writer() {
        // Wire a real StreamWriterManager (default modes incl. Trace) so
        // send_data actually writes a frame to the channel.
        let swm = StreamWriterManager::new(None);
        let mgr = Arc::new(SpanManager::new("trace-emit"));
        let h = TraceAgentHandler::new(swm.get_trace_writer(), Arc::clone(&mgr));
        let _root = mgr.create_agent_span(None);
        h.handle(&TracerEvent::Agent(AgentEvent::Start {
            invoke_type: InvokeType::Llm,
            invoke_id: "inv-emit".into(),
            inputs: json!({"q": 1}),
            instance_info: None,
        }))
        .unwrap();
        // The frame was emitted to the trace writer's emitter; take the receiver
        // and confirm one frame arrived with type "tracer_agent".
        let mut rx = swm.take_receiver().expect("receiver present");
        let frame = rx.try_recv();
        assert!(frame.is_ok(), "expected an emitted trace frame");
        let frame = frame.unwrap();
        // OutputSchema payload = {type: "tracer_agent", payload: {...span}}
        assert_eq!(frame.type_, "trace");
        assert_eq!(frame.payload["type"], "tracer_agent");
        assert_eq!(frame.payload["payload"]["invoke_id"], "inv-emit");
        assert_eq!(frame.payload["payload"]["status"], "start");
    }
}
