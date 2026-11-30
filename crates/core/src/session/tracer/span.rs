//! Tracer span structs - mirrors Java `com.openjiuwen.core.session.tracer.{Span,
//! TraceAgentSpan, TraceWorkflowSpan}`.
//!
//! Composition (not inheritance): `TraceAgentSpan` / `TraceWorkflowSpan` hold a
//! flattened `Span base` field plus their own fields. `#[serde(flatten)]`
//! serializes the base fields at the top level (parity with Java's inherited
//! fields), and `rename_all = "snake_case"` matches the Python origin + the
//! kwargs/update protocol (Java has no Jackson annotations so its default JSON
//! is camelCase; snake_case is the cross-language parity target per the
//! core-rust-sink redesign).
//!
//! Time fields are epoch millis (`i64`) - Java's `LocalDateTime` is replaced
//! with a `chrono`-free epoch representation (no `chrono` dependency). The
//! `update_field` protocol mirrors Java's `setField` switch (spreads a metadata
//! map onto typed fields, accepting both snake_case and camelCase keys).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The heterogeneous span union stored by `SpanManager` and mutated by the
/// handlers (Java stores `Map<String, Span>` where `Span` is the base type).
///
/// Serialize-only (custom `impl Serialize` emits the inner span's fields flat,
/// with no discriminator tag) - the span is only ever written to the trace
/// stream as a `TraceSchema` payload, never read back from the wire in this
/// subsystem. A tagless `#[serde(untagged)]` derive would be ambiguous on
/// deserialize (all variant fields are optional, so a workflow span would
/// mis-parse as agent); the custom serializer avoids that without adding a
/// discriminator field Java's wire doesn't carry.
#[derive(Debug, Clone)]
pub enum SpanKind {
    Agent(TraceAgentSpan),
    Workflow(TraceWorkflowSpan),
}

impl Serialize for SpanKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            SpanKind::Agent(s) => s.serialize(serializer),
            SpanKind::Workflow(s) => s.serialize(serializer),
        }
    }
}

impl SpanKind {
    pub fn invoke_id(&self) -> &str {
        match self {
            SpanKind::Agent(s) => &s.base.invoke_id,
            SpanKind::Workflow(s) => &s.base.invoke_id,
        }
    }

    pub fn trace_id(&self) -> &str {
        match self {
            SpanKind::Agent(s) => &s.base.trace_id,
            SpanKind::Workflow(s) => &s.base.trace_id,
        }
    }

    /// Mutate a field by name (Java `Span.setField` switch). Accepts snake_case
    /// and camelCase; unknown keys are ignored (Java `default` fall-through).
    pub fn update_field(&mut self, key: &str, value: Value) {
        match self {
            SpanKind::Agent(s) => s.update_field(key, value),
            SpanKind::Workflow(s) => s.update_field(key, value),
        }
    }

    /// Bulk update from a map (Java `Span.update(Map)`).
    pub fn update(&mut self, data: &Map<String, Value>) {
        for (k, v) in data {
            self.update_field(k, v.clone());
        }
    }

    pub fn append_child_invoke_id(&mut self, child: &str) {
        let list = match self {
            SpanKind::Agent(s) => &mut s.base.child_invokes_id,
            SpanKind::Workflow(s) => &mut s.base.child_invokes_id,
        };
        let l = list.get_or_insert_with(Vec::new);
        if !l.iter().any(|c| c == child) {
            l.push(child.to_string());
        }
    }

    pub fn status(&self) -> Option<&str> {
        match self {
            SpanKind::Agent(s) => s.base.status.as_deref(),
            SpanKind::Workflow(s) => s.base.status.as_deref(),
        }
    }

    pub fn set_status(&mut self, status: &str) {
        match self {
            SpanKind::Agent(s) => s.base.status = Some(status.to_string()),
            SpanKind::Workflow(s) => s.base.status = Some(status.to_string()),
        }
    }

    pub fn error(&self) -> Option<&Value> {
        match self {
            SpanKind::Agent(s) => s.base.error.as_ref(),
            SpanKind::Workflow(s) => s.base.error.as_ref(),
        }
    }

    pub fn end_time(&self) -> Option<i64> {
        match self {
            SpanKind::Agent(s) => s.base.end_time,
            SpanKind::Workflow(s) => s.base.end_time,
        }
    }

    pub fn on_invoke_data(&self) -> Option<&[Value]> {
        match self {
            SpanKind::Agent(s) => s.base.on_invoke_data.as_deref(),
            SpanKind::Workflow(s) => s.base.on_invoke_data.as_deref(),
        }
    }

    pub fn start_time(&self) -> Option<i64> {
        match self {
            SpanKind::Agent(s) => s.base.start_time,
            SpanKind::Workflow(s) => s.base.start_time,
        }
    }
}

// ---- Span (base) ----

/// Base span (Java `Span`). All times are epoch millis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Span {
    pub trace_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_time: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
    pub invoke_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_invoke_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_invokes_id: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_invoke_data: Option<Vec<Value>>,
}

impl Span {
    pub fn new(trace_id: &str, invoke_id: &str, parent_invoke_id: Option<&str>) -> Self {
        Self {
            trace_id: trace_id.to_string(),
            invoke_id: invoke_id.to_string(),
            parent_invoke_id: parent_invoke_id.map(|s| s.to_string()),
            ..Default::default()
        }
    }

    /// Set a base field by name (Java `Span.setField`). Returns `true` if
    /// recognized. `child_invokes_id` is mutated via `appendChildInvokeId`,
    /// not here (Java parity: it's absent from `setField`).
    pub fn set_field(&mut self, name: &str, value: Value) -> bool {
        match name {
            "start_time" | "startTime" => {
                self.start_time = value.as_i64();
            }
            "end_time" | "endTime" => {
                self.end_time = value.as_i64();
            }
            "inputs" => self.inputs = Some(value),
            "outputs" => {
                self.outputs = if value.is_null() { None } else { Some(value) };
            }
            "error" => self.error = Some(value),
            "status" => self.status = value.as_str().map(|s| s.to_string()),
            "on_invoke_data" | "onInvokeData" => {
                self.on_invoke_data = match value {
                    Value::Array(a) => Some(a),
                    _ => None,
                }
            }
            _ => return false,
        }
        true
    }
}

// ---- TraceAgentSpan ----

/// Agent span (Java `TraceAgentSpan extends Span`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TraceAgentSpan {
    #[serde(flatten)]
    pub base: Span,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invoke_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_data: Option<Value>,
}

impl TraceAgentSpan {
    pub fn new(trace_id: &str, invoke_id: &str, parent_invoke_id: Option<&str>) -> Self {
        Self {
            base: Span::new(trace_id, invoke_id, parent_invoke_id),
            ..Default::default()
        }
    }

    pub fn update_field(&mut self, key: &str, value: Value) {
        match key {
            "invoke_type" | "invokeType" => {
                self.invoke_type = value.as_str().map(|s| s.to_string());
            }
            "name" => self.name = value.as_str().map(|s| s.to_string()),
            "elapsed_time" | "elapsedTime" => {
                self.elapsed_time = value.as_str().map(|s| s.to_string());
            }
            "meta_data" | "metaData" => self.meta_data = Some(value),
            other => {
                self.base.set_field(other, value);
            }
        }
    }

    /// Bulk update from a map (Java `Span.update(Map)`).
    pub fn update(&mut self, data: &Map<String, Value>) {
        for (k, v) in data {
            self.update_field(k, v.clone());
        }
    }
}

// ---- TraceWorkflowSpan ----

/// Workflow span (Java `TraceWorkflowSpan extends Span`). `execution_id` defaults
/// to `trace_id` (Java ctor parity); `parent_node_id` is set at construction.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TraceWorkflowSpan {
    #[serde(flatten)]
    pub base: Span,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_index: Option<i64>,
    /// NOT in Java's `setField` (only the typed setter) - dead in this
    /// subsystem; kept for serde/snapshot parity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_invoke_data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactive_inputs: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_inputs: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_outputs: Option<Vec<Value>>,
}

impl TraceWorkflowSpan {
    pub fn new(
        trace_id: &str,
        invoke_id: &str,
        parent_invoke_id: Option<&str>,
        parent_node_id: &str,
    ) -> Self {
        Self {
            base: Span::new(trace_id, invoke_id, parent_invoke_id),
            execution_id: Some(trace_id.to_string()),
            parent_node_id: Some(parent_node_id.to_string()),
            ..Default::default()
        }
    }

    pub fn append_stream_output(&mut self, chunk: Value) {
        let l = self.stream_outputs.get_or_insert_with(Vec::new);
        l.push(chunk);
    }

    pub fn append_stream_input(&mut self, chunk: Value) {
        let l = self.stream_inputs.get_or_insert_with(Vec::new);
        l.push(chunk);
    }

    /// Set a workflow field by name (Java `TraceWorkflowSpan.setField`). Mirrors
    /// Java: `llm_invoke_data` is intentionally absent (only the typed setter).
    pub fn update_field(&mut self, key: &str, value: Value) {
        match key {
            "execution_id" | "executionId" => {
                self.execution_id = value.as_str().map(|s| s.to_string());
            }
            "source_ids" | "sourceIds" => {
                self.source_ids = match value {
                    Value::Array(a) => Some(
                        a.into_iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect(),
                    ),
                    _ => None,
                };
            }
            "workflow_id" | "workflowId" => {
                self.workflow_id = value.as_str().map(|s| s.to_string());
            }
            "workflow_version" | "workflowVersion" => {
                self.workflow_version = value.as_str().map(|s| s.to_string());
            }
            "workflow_name" | "workflowName" => {
                self.workflow_name = value.as_str().map(|s| s.to_string());
            }
            "component_id" | "componentId" => {
                self.component_id = value.as_str().map(|s| s.to_string());
            }
            "component_name" | "componentName" => {
                self.component_name = value.as_str().map(|s| s.to_string());
            }
            "component_type" | "componentType" => {
                self.component_type = value.as_str().map(|s| s.to_string());
            }
            "loop_node_id" | "loopNodeId" => {
                self.loop_node_id = value.as_str().map(|s| s.to_string());
            }
            "loop_index" | "loopIndex" => {
                self.loop_index = value.as_i64();
            }
            "parent_node_id" | "parentNodeId" => {
                self.parent_node_id = value.as_str().map(|s| s.to_string());
            }
            "interactive_inputs" | "interactiveInputs" => {
                self.interactive_inputs = Some(value);
            }
            "stream_inputs" | "streamInputs" => {
                self.stream_inputs = match value {
                    Value::Array(a) => Some(a),
                    _ => None,
                };
            }
            "stream_outputs" | "streamOutputs" => {
                self.stream_outputs = match value {
                    Value::Array(a) => Some(a),
                    _ => None,
                };
            }
            other => {
                self.base.set_field(other, value);
            }
        }
    }

    /// Bulk update from a map (Java `Span.update(Map)`).
    pub fn update(&mut self, data: &Map<String, Value>) {
        for (k, v) in data {
            self.update_field(k, v.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn trace_agent_span_serde_roundtrip_snake_case() {
        let mut span = TraceAgentSpan::new("trace-1", "inv-1", Some("parent-0"));
        span.invoke_type = Some("llm".into());
        span.name = Some("DashScope".into());
        span.elapsed_time = Some("1.23s".into());
        span.base.start_time = Some(1700000000000);
        span.base.inputs = Some(json!({"prompt": "hi"}));
        span.base.status = Some("running".into());

        let v = serde_json::to_value(&span).unwrap();
        // snake_case parity target:
        assert_eq!(v["trace_id"], "trace-1");
        assert_eq!(v["invoke_id"], "inv-1");
        assert_eq!(v["parent_invoke_id"], "parent-0");
        assert_eq!(v["invoke_type"], "llm");
        assert_eq!(v["elapsed_time"], "1.23s");
        assert_eq!(v["start_time"].as_i64(), Some(1700000000000));
        assert_eq!(v["status"], "running");
        // skipped-None fields absent:
        assert!(v.get("end_time").is_none());
        assert!(v.get("error").is_none());

        let back: TraceAgentSpan = serde_json::from_value(v).unwrap();
        assert_eq!(back.base.invoke_id, "inv-1");
        assert_eq!(back.invoke_type.as_deref(), Some("llm"));
        assert_eq!(back.base.parent_invoke_id.as_deref(), Some("parent-0"));
    }

    #[test]
    fn trace_workflow_span_execution_id_defaults_to_trace_id() {
        let span = TraceWorkflowSpan::new("trace-9", "inv-9", None, "node-3");
        assert_eq!(span.execution_id.as_deref(), Some("trace-9"));
        assert_eq!(span.parent_node_id.as_deref(), Some("node-3"));
        assert_eq!(span.base.trace_id, "trace-9");
    }

    #[test]
    fn workflow_span_update_field_spreads_metadata() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        let mut meta = Map::new();
        meta.insert("workflow_id".into(), json!("wf-1"));
        meta.insert("workflow_version".into(), json!("v2"));
        meta.insert("component_type".into(), json!("llm"));
        meta.insert("loop_index".into(), json!(3));
        meta.insert("unknown_key".into(), json!(42));
        span.update(&meta);

        assert_eq!(span.workflow_id.as_deref(), Some("wf-1"));
        assert_eq!(span.workflow_version.as_deref(), Some("v2"));
        assert_eq!(span.component_type.as_deref(), Some("llm"));
        assert_eq!(span.loop_index, Some(3));
        // unknown key ignored (no base field "unknown_key"):
        assert!(span.base.outputs.is_none());
    }

    #[test]
    fn workflow_span_accepts_camel_case_keys() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        span.update_field("workflowId", json!("wf-2"));
        span.update_field("componentName", json!("comp"));
        assert_eq!(span.workflow_id.as_deref(), Some("wf-2"));
        assert_eq!(span.component_name.as_deref(), Some("comp"));
    }

    #[test]
    fn workflow_span_append_stream_io() {
        let mut span = TraceWorkflowSpan::new("t", "i", None, "n");
        span.append_stream_input(json!("in-1"));
        span.append_stream_output(json!(1));
        span.append_stream_output(json!(2));
        assert_eq!(span.stream_inputs.as_ref().unwrap().len(), 1);
        assert_eq!(
            span.stream_outputs.as_ref().unwrap(),
            &vec![json!(1), json!(2)]
        );
    }

    #[test]
    fn span_kind_dispatch_and_child_append() {
        let mut a = SpanKind::Agent(TraceAgentSpan::new("t", "a1", None));
        let mut w = SpanKind::Workflow(TraceWorkflowSpan::new("t", "w1", Some("a1"), "n"));
        a.append_child_invoke_id("w1");
        match &a {
            SpanKind::Agent(s) => assert_eq!(
                s.base.child_invokes_id.as_deref(),
                Some(&["w1".to_string()][..])
            ),
            _ => unreachable!(),
        }
        assert_eq!(a.invoke_id(), "a1");
        assert_eq!(w.invoke_id(), "w1");
        assert_eq!(w.trace_id(), "t");

        w.update_field("status", json!("running"));
        assert_eq!(w.status(), Some("running"));
    }

    #[test]
    fn span_kind_serialize_emits_inner_fields_flat() {
        // SpanKind is serialize-only (no discriminator); emission writes the
        // inner span's fields flat into the TraceSchema payload.
        let span = SpanKind::Agent(TraceAgentSpan::new("t", "i", None));
        let v = serde_json::to_value(&span).unwrap();
        assert_eq!(v["trace_id"], "t");
        assert_eq!(v["invoke_id"], "i");
        assert!(v.get("SpanKind").is_none()); // no enum tag
        assert!(v.get("Agent").is_none());

        let wf = SpanKind::Workflow(TraceWorkflowSpan::new("t", "w", None, "n"));
        let wv = serde_json::to_value(&wf).unwrap();
        assert_eq!(wv["invoke_id"], "w");
        assert_eq!(wv["execution_id"], "t");
        assert_eq!(wv["parent_node_id"], "n");
    }
}
