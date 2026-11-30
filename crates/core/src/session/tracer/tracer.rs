//! Tracer coordinator - mirrors Java `com.openjiuwen.core.session.tracer.Tracer`.
//!
//! Owns a random `trace_id`, the agent `SpanManager`, and a per-`parent_node_id`
//! dict of workflow `SpanManager`s. `init` wires the two tracer handlers
//! (`TraceAgentHandler` + root `TraceWorkflowHandler`) into the `CallbackManager`;
//! `register_workflow_span_manager` adds per-node workflow handlers for nested
//! workflows.
//!
//! Shared ownership: `SpanManager`s are `Arc`-shared between `Tracer` and the
//! handlers (both mutate them); `CallbackManager` + `StreamWriterManager` are
//! `Arc`-shared with the owning session. No borrow cycle (handlers hold
//! `Arc<SpanManager>` + an owned `StreamWriter` clone, never the `SWM` itself).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::session::callback::CallbackManager;
use crate::session::stream_emitter::StreamWriterManager;
use crate::session::tracer::enums::{workflow_handler_key, TracerEvent, TracerHandlerName};
use crate::session::tracer::handlers::{TraceAgentHandler, TraceWorkflowHandler};
use crate::session::tracer::span::{SpanKind, TraceWorkflowSpan};
use crate::session::tracer::span_manager::SpanManager;

/// Tracer coordinator (Java `Tracer`).
pub struct Tracer {
    trace_id: String,
    tracer_agent_span_manager: Arc<SpanManager>,
    tracer_workflow_span_manager_dict: Mutex<HashMap<String, Arc<SpanManager>>>,
    callback_manager: Mutex<Option<Arc<CallbackManager>>>,
    stream_writer_manager: Mutex<Option<Arc<StreamWriterManager>>>,
}

impl Tracer {
    /// Assign a random `trace_id` and create the agent span manager. Handlers
    /// are NOT registered until `init` (Java parity).
    pub fn new() -> Self {
        let trace_id = Uuid::new_v4().to_string();
        Self {
            trace_id: trace_id.clone(),
            tracer_agent_span_manager: Arc::new(SpanManager::new(&trace_id)),
            tracer_workflow_span_manager_dict: Mutex::new(HashMap::new()),
            callback_manager: Mutex::new(None),
            stream_writer_manager: Mutex::new(None),
        }
    }

    /// Wire the tracer handlers into the callback manager (Java `init`). Creates
    /// the agent handler + the root workflow handler (`parent_node_id = ""`).
    pub fn init(
        &self,
        stream_writer_manager: Arc<StreamWriterManager>,
        callback_manager: Arc<CallbackManager>,
    ) {
        let trace_writer = stream_writer_manager.get_trace_writer();
        // Agent handler shares the agent span manager.
        let agent_handler = Arc::new(TraceAgentHandler::new(
            trace_writer.clone(),
            Arc::clone(&self.tracer_agent_span_manager),
        ));
        callback_manager.register_one(TracerHandlerName::TraceAgent.value(), agent_handler);

        // Root workflow span manager (parent_node_id "").
        let root_wf_mgr = Arc::new(SpanManager::new(&self.trace_id));
        let workflow_handler = Arc::new(TraceWorkflowHandler::new(
            trace_writer.clone(),
            Arc::clone(&root_wf_mgr),
        ));
        callback_manager.register_one(TracerHandlerName::TracerWorkflow.value(), workflow_handler);
        if let Ok(mut dict) = self.tracer_workflow_span_manager_dict.lock() {
            dict.insert(String::new(), root_wf_mgr);
        }

        if let (Ok(mut cm), Ok(mut swm)) = (
            self.callback_manager.lock(),
            self.stream_writer_manager.lock(),
        ) {
            *cm = Some(callback_manager);
            *swm = Some(stream_writer_manager);
        }
    }

    /// Whether workflow trace handlers are registered (Python
    /// `workflow_handler_valid`: `len(self._workflow_handlers) > 0`).
    ///
    /// Python populates `_workflow_handlers` in `Tracer.init`; here `init`
    /// both sets `callback_manager` AND registers the workflow handler, so
    /// "init has run" is the equivalent condition (before init there are no
    /// handlers; the graph vertex layer gates every trace call on this).
    pub fn workflow_handler_valid(&self) -> bool {
        self.callback_manager
            .lock()
            .map(|cm| cm.is_some())
            .unwrap_or(false)
    }

    /// Register a per-`parent_node_id` workflow span manager + handler (Java
    /// `registerWorkflowSpanManager`). The handler is registered as
    /// `"tracer_workflow.<parent_node_id>"`.
    pub fn register_workflow_span_manager(&self, parent_node_id: &str) {
        let (cm, swm) = match (
            self.callback_manager.lock(),
            self.stream_writer_manager.lock(),
        ) {
            (Ok(cm), Ok(swm)) => (cm, swm),
            _ => return,
        };
        let (cm, swm) = (cm.as_ref(), swm.as_ref());
        let (cm, swm) = match (cm, swm) {
            (Some(cm), Some(swm)) => (cm.clone(), swm.clone()),
            _ => return,
        };
        let mgr = Arc::new(SpanManager::with_parent(&self.trace_id, parent_node_id));
        let handler = Arc::new(TraceWorkflowHandler::new(
            swm.get_trace_writer(),
            Arc::clone(&mgr),
        ));
        cm.register_one(&workflow_handler_key(parent_node_id), handler);
        if let Ok(mut dict) = self.tracer_workflow_span_manager_dict.lock() {
            dict.insert(parent_node_id.to_string(), mgr);
        }
    }

    /// Route an event to its handler via the callback manager (Java `trigger`,
    /// which suffixes the workflow handler key with `parent_node_id`).
    pub fn trigger(&self, event: &TracerEvent) -> Result<(), crate::common::exception::BaseError> {
        let cm = match self.callback_manager.lock().ok().and_then(|c| c.clone()) {
            Some(cm) => cm,
            None => return Ok(()), // not initialized - silent (Java: tracer null -> no-op)
        };
        cm.trigger(&event.handler_key(), event)
    }

    /// Look up a workflow span (Java `getWorkflowSpan`).
    pub fn get_workflow_span(
        &self,
        invoke_id: &str,
        parent_node_id: &str,
    ) -> Option<TraceWorkflowSpan> {
        let mgr = self.workflow_span_manager(parent_node_id)?;
        match mgr.get_span(invoke_id)? {
            SpanKind::Workflow(s) => Some(s),
            _ => None,
        }
    }

    /// Pop a workflow span (Java `popWorkflowSpan`).
    pub fn pop_workflow_span(&self, invoke_id: &str, parent_node_id: &str) {
        if let Some(mgr) = self.workflow_span_manager(parent_node_id) {
            mgr.pop_span(invoke_id);
        }
    }

    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    pub fn get_tracer_agent_span_manager(&self) -> &Arc<SpanManager> {
        &self.tracer_agent_span_manager
    }

    /// Snapshot of the workflow span-manager dict (Java returns the live map;
    /// Rust clones the `Arc`s out from under the lock to avoid borrowing across
    /// the boundary).
    pub fn get_tracer_workflow_span_manager_dict(&self) -> HashMap<String, Arc<SpanManager>> {
        self.tracer_workflow_span_manager_dict
            .lock()
            .map(|d| d.clone())
            .unwrap_or_default()
    }

    fn workflow_span_manager(&self, parent_node_id: &str) -> Option<Arc<SpanManager>> {
        self.tracer_workflow_span_manager_dict
            .lock()
            .ok()?
            .get(parent_node_id)
            .cloned()
    }
}

impl Default for Tracer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tracer::enums::{AgentEvent, InvokeType};
    use serde_json::json;

    fn wired_tracer() -> (Tracer, Arc<CallbackManager>, Arc<StreamWriterManager>) {
        let cm = Arc::new(CallbackManager::new());
        let swm = Arc::new(StreamWriterManager::new(None));
        let tracer = Tracer::new();
        tracer.init(Arc::clone(&swm), Arc::clone(&cm));
        (tracer, cm, swm)
    }

    #[test]
    fn init_registers_agent_and_root_workflow_handlers() {
        let (tracer, cm, _swm) = wired_tracer();
        assert!(cm
            .get_handler(TracerHandlerName::TraceAgent.value())
            .is_some());
        assert!(cm
            .get_handler(TracerHandlerName::TracerWorkflow.value())
            .is_some());
        assert_eq!(cm.len(), 2);
        // root workflow manager keyed under "":
        assert!(tracer.workflow_span_manager("").is_some());
    }

    #[test]
    fn trigger_routes_agent_event_to_handler() {
        let (tracer, _cm, _swm) = wired_tracer();
        // Create the root agent span first (AgentSession does this in its ctor).
        let _root = tracer
            .get_tracer_agent_span_manager()
            .create_agent_span(None);

        tracer
            .trigger(&TracerEvent::Agent(AgentEvent::Start {
                invoke_type: InvokeType::Llm,
                invoke_id: "inv-trig".into(),
                inputs: json!({"q": "hi"}),
                instance_info: None,
            }))
            .unwrap();

        let span = tracer
            .get_tracer_agent_span_manager()
            .get_span("inv-trig")
            .unwrap();
        match span {
            SpanKind::Agent(s) => assert_eq!(s.invoke_type.as_deref(), Some("llm")),
            _ => unreachable!(),
        }
    }

    #[test]
    fn register_workflow_span_manager_adds_per_node_handler() {
        let (tracer, cm, _swm) = wired_tracer();
        tracer.register_workflow_span_manager("node-7");
        assert!(cm.get_handler("tracer_workflow.node-7").is_some());
        assert!(tracer.workflow_span_manager("node-7").is_some());
    }

    #[test]
    fn trigger_routes_workflow_event_to_per_node_handler() {
        let (tracer, _cm, _swm) = wired_tracer();
        tracer.register_workflow_span_manager("node-9");

        tracer
            .trigger(&TracerEvent::Workflow(
                crate::session::tracer::enums::WorkflowEvent::CallDone {
                    invoke_id: "wf-9".into(),
                    parent_node_id: "node-9".into(),
                    outputs: json!({"done": true}),
                },
            ))
            .unwrap();

        let span = tracer.get_workflow_span("wf-9", "node-9").unwrap();
        assert_eq!(span.base.outputs.as_ref().unwrap()["done"], true);
        assert_eq!(span.base.status.as_deref(), Some("finish"));
    }

    #[test]
    fn pop_workflow_span_removes_it() {
        let (tracer, _cm, _swm) = wired_tracer();
        tracer.register_workflow_span_manager("n");
        tracer
            .trigger(&TracerEvent::Workflow(
                crate::session::tracer::enums::WorkflowEvent::CallStart {
                    invoke_id: "wf-p".into(),
                    parent_node_id: "n".into(),
                    metadata: Default::default(),
                    inputs: json!({}),
                    need_send: false,
                    source_ids: vec![],
                },
            ))
            .unwrap();
        assert!(tracer.get_workflow_span("wf-p", "n").is_some());
        tracer.pop_workflow_span("wf-p", "n");
        assert!(tracer.get_workflow_span("wf-p", "n").is_none());
    }

    #[test]
    fn trace_id_is_set_and_unique() {
        let t1 = Tracer::new();
        let t2 = Tracer::new();
        assert!(!t1.trace_id().is_empty());
        assert_ne!(t1.trace_id(), t2.trace_id());
    }
}
