//! Span manager - mirrors Java `com.openjiuwen.core.session.tracer.SpanManager`.
//!
//! Owns the per-trace span registry (`invoke_id -> SpanKind`) plus an insertion
//! order list (so `get_last_span` returns the most-recently-touched span, mirroring
//! Java's `ArrayList order`). Interior-mutable via `Mutex` so a `&SpanManager`
//! (shared behind `Arc` between `Tracer` and its handlers) can mutate.
//!
//! Parent/child linking (Java `refreshParentChildSpan`): when a span is created
//! with a parent, the child's `parent_invoke_id` is set at construction and the
//! parent's `child_invokes_id` is appended here. Spans are stored as owned
//! `SpanKind` clones; handlers fetch a clone, mutate it, then `refresh_span_record`
//! to persist - equivalent to Java's live-object mutation + `refreshSpanRecord`.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::session::tracer::span::{SpanKind, TraceAgentSpan, TraceWorkflowSpan};

/// Per-trace span registry (Java `SpanManager`).
pub struct SpanManager {
    trace_id: String,
    parent_node_id: String,
    order: Mutex<Vec<String>>,
    session_spans: Mutex<HashMap<String, SpanKind>>,
}

impl SpanManager {
    pub fn new(trace_id: &str) -> Self {
        Self::with_parent(trace_id, "")
    }

    pub fn with_parent(trace_id: &str, parent_node_id: &str) -> Self {
        let pnid = if parent_node_id.is_empty() {
            String::new()
        } else {
            parent_node_id.to_string()
        };
        Self {
            trace_id: trace_id.to_string(),
            parent_node_id: pnid,
            order: Mutex::new(Vec::new()),
            session_spans: Mutex::new(HashMap::new()),
        }
    }

    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    pub fn parent_node_id(&self) -> &str {
        &self.parent_node_id
    }

    /// Get a span by invoke_id (Java `getSpan` - null if not in `order`).
    pub fn get_span(&self, invoke_id: &str) -> Option<SpanKind> {
        let in_order = self.order.lock().ok()?.iter().any(|i| i == invoke_id);
        if !in_order {
            return None;
        }
        self.session_spans.lock().ok()?.get(invoke_id).cloned()
    }

    /// Remove a span (Java `popSpan`).
    pub fn pop_span(&self, invoke_id: &str) {
        if let Ok(mut order) = self.order.lock() {
            order.retain(|i| i != invoke_id);
        }
        if let Ok(mut spans) = self.session_spans.lock() {
            spans.remove(invoke_id);
        }
    }

    /// Insert/replace a span and record its invoke_id in `order`
    /// (Java `refreshSpanRecord`).
    pub fn refresh_span_record(&self, invoke_id: &str, span: &SpanKind) {
        if let (Ok(mut order), Ok(mut spans)) = (self.order.lock(), self.session_spans.lock()) {
            if !order.iter().any(|i| i == invoke_id) {
                order.push(invoke_id.to_string());
            }
            spans.insert(invoke_id.to_string(), span.clone());
        }
    }

    /// Convenience: persist a span under its own invoke_id.
    pub fn store_span(&self, span: &SpanKind) {
        self.refresh_span_record(span.invoke_id(), span);
    }

    /// Map-based update (Java `updateSpan(span, data)` - `span.update(data)` then
    /// `refreshSpanRecord`). Mutates `span` in place and persists.
    pub fn update_span(&self, span: &mut SpanKind, data: &Map<String, Value>) {
        span.update(data);
        self.refresh_span_record(span.invoke_id(), span);
    }

    /// Most-recently-touched span (Java `getLastSpan` - null if `order` empty).
    pub fn get_last_span(&self) -> Option<SpanKind> {
        let last_id = self.order.lock().ok()?.last().cloned()?;
        self.session_spans.lock().ok()?.get(&last_id).cloned()
    }

    /// Create an agent span parented to `parent` (Java `createAgentSpan`).
    /// Generates a random invoke_id (UUID), sets `parent_invoke_id`, links the
    /// parent's `child_invokes_id`, stores, and returns the owned span.
    pub fn create_agent_span(&self, parent: Option<&SpanKind>) -> TraceAgentSpan {
        let invoke_id = Uuid::new_v4().to_string();
        self.create_agent_span_with_id(&invoke_id, parent)
    }

    /// Create an agent span with an explicit invoke_id (used by
    /// `get_or_create_agent_span` when the handler is invoked directly with an
    /// id that has no pre-created span - e.g. the decorator pre-creates, but a
    /// direct `handle(Start { invoke_id })` call does not).
    pub fn create_agent_span_with_id(
        &self,
        invoke_id: &str,
        parent: Option<&SpanKind>,
    ) -> TraceAgentSpan {
        let parent_invoke_id = parent.map(|p| p.invoke_id().to_string());
        let span = TraceAgentSpan::new(&self.trace_id, invoke_id, parent_invoke_id.as_deref());
        self.link_parent_and_store(invoke_id, &SpanKind::Agent(span.clone()), parent);
        span
    }

    /// Create a workflow span with an explicit invoke_id (Java `createWorkflowSpan`).
    pub fn create_workflow_span(
        &self,
        invoke_id: &str,
        parent: Option<&SpanKind>,
    ) -> TraceWorkflowSpan {
        let parent_invoke_id = parent.map(|p| p.invoke_id().to_string());
        let span = TraceWorkflowSpan::new(
            &self.trace_id,
            invoke_id,
            parent_invoke_id.as_deref(),
            &self.parent_node_id,
        );
        self.link_parent_and_store(invoke_id, &SpanKind::Workflow(span.clone()), parent);
        span
    }

    /// Get an existing agent span by invoke_id, or create one parented to the
    /// last span (Java `TraceAgentHandler.getTracerAgentSpan`). When an id is
    /// given but no span exists, the new span is created WITH that id (not a
    /// random UUID) so the invoke_id-based event routing stays correlated -
    /// the decorator pre-creates, so this path only fires on direct handler
    /// calls.
    pub fn get_or_create_agent_span(&self, invoke_id: Option<&str>) -> TraceAgentSpan {
        if let Some(id) = invoke_id {
            if let Some(SpanKind::Agent(s)) = self.get_span(id) {
                return s;
            }
            let last = self.get_last_span();
            return self.create_agent_span_with_id(id, last.as_ref());
        }
        let last = self.get_last_span();
        self.create_agent_span(last.as_ref())
    }

    /// Get an existing workflow span by invoke_id, or create one parented to
    /// the last span (Java `TraceWorkflowHandler.getTracerWorkflowSpan`).
    pub fn get_or_create_workflow_span(&self, invoke_id: &str) -> TraceWorkflowSpan {
        if let Some(SpanKind::Workflow(s)) = self.get_span(invoke_id) {
            return s;
        }
        let last = self.get_last_span();
        self.create_workflow_span(invoke_id, last.as_ref())
    }

    /// Append `child.invoke_id` to the parent's `child_invokes_id` (mutating the
    /// parent stored in the map), then store the child (Java
    /// `refreshParentChildSpan`).
    fn link_parent_and_store(&self, invoke_id: &str, span: &SpanKind, parent: Option<&SpanKind>) {
        if let Some(p) = parent {
            let pid = p.invoke_id().to_string();
            if let Ok(mut spans) = self.session_spans.lock() {
                if let Some(parent_span) = spans.get_mut(&pid) {
                    parent_span.append_child_invoke_id(invoke_id);
                }
            }
        }
        self.refresh_span_record(invoke_id, span);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn create_agent_span_links_parent_and_stores() {
        let mgr = SpanManager::new("trace-1");
        let root = mgr.create_agent_span(None); // parented to nothing
        let child = mgr.create_agent_span(Some(&SpanKind::Agent(root.clone())));
        assert_eq!(
            child.base.parent_invoke_id.as_deref(),
            Some(root.base.invoke_id.as_str())
        );
        // parent's child_invokes_id updated:
        let stored_root = mgr.get_span(&root.base.invoke_id).unwrap();
        match stored_root {
            SpanKind::Agent(s) => {
                assert_eq!(
                    s.base.child_invokes_id.as_deref(),
                    Some(&[child.base.invoke_id.clone()][..])
                )
            }
            _ => unreachable!(),
        }
        // child stored + in order:
        assert!(mgr.get_span(&child.base.invoke_id).is_some());
        assert_eq!(
            mgr.get_last_span().unwrap().invoke_id(),
            child.base.invoke_id
        );
    }

    #[test]
    fn get_or_create_agent_span_returns_existing() {
        let mgr = SpanManager::new("trace-1");
        let created = mgr.create_agent_span(None);
        let id = created.base.invoke_id.clone();
        let fetched = mgr.get_or_create_agent_span(Some(&id));
        assert_eq!(fetched.base.invoke_id, id);
        // None -> creates new parented to last (the just-created span):
        let new = mgr.get_or_create_agent_span(None);
        assert_ne!(new.base.invoke_id, id);
        assert_eq!(new.base.parent_invoke_id.as_deref(), Some(id.as_str()));
    }

    #[test]
    fn create_workflow_span_uses_explicit_invoke_id_and_parent_node() {
        let mgr = SpanManager::with_parent("trace-2", "node-5");
        let wf = mgr.create_workflow_span("wf-inv", None);
        assert_eq!(wf.base.invoke_id, "wf-inv");
        assert_eq!(wf.parent_node_id.as_deref(), Some("node-5"));
        assert_eq!(wf.execution_id.as_deref(), Some("trace-2"));
    }

    #[test]
    fn pop_span_removes_from_order_and_map() {
        let mgr = SpanManager::new("trace-1");
        let a = mgr.create_agent_span(None);
        let id = a.base.invoke_id.clone();
        assert!(mgr.get_span(&id).is_some());
        mgr.pop_span(&id);
        assert!(mgr.get_span(&id).is_none());
        assert!(mgr.get_last_span().is_none());
    }

    #[test]
    fn update_span_applies_map_and_persists() {
        let mgr = SpanManager::new("trace-1");
        let mut a = mgr.create_agent_span(None);
        let id = a.base.invoke_id.clone();
        let mut data = Map::new();
        data.insert("invoke_type".into(), json!("llm"));
        data.insert("inputs".into(), json!({"q": "hi"}));
        mgr.update_span(&mut SpanKind::Agent(a), &data);
        let stored = mgr.get_span(&id).unwrap();
        match stored {
            SpanKind::Agent(s) => {
                assert_eq!(s.invoke_type.as_deref(), Some("llm"));
                assert_eq!(s.base.inputs.as_ref().unwrap()["q"], "hi");
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn get_span_absent_returns_none() {
        let mgr = SpanManager::new("trace-1");
        assert!(mgr.get_span("nope").is_none());
        assert!(mgr.get_last_span().is_none());
    }
}
