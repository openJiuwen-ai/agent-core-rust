//! Opaque workflow spec (Java `com.openjiuwen.core.workflow.WorkflowSpec`).
//!
//! Carried as `Value` maps since the session/runner layer only reads/passes it
//! - the engine that interprets edges / comp-configs stays Java.

use serde_json::{Map, Value};

/// Opaque workflow spec (Java `WorkflowSpec`). Carried as `Value` maps since the
/// session layer only reads/passes it - the engine that interprets edges /
/// comp-configs stays Java.
#[derive(Debug, Clone, Default)]
pub struct WorkflowSpec {
    edges: Map<String, Value>,
    stream_edges: Map<String, Value>,
    comp_configs: Map<String, Value>,
    start_nodes: Vec<Value>,
}

impl WorkflowSpec {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn edges(&self) -> &Map<String, Value> {
        &self.edges
    }
    pub fn stream_edges(&self) -> &Map<String, Value> {
        &self.stream_edges
    }
    pub fn comp_configs(&self) -> &Map<String, Value> {
        &self.comp_configs
    }
    pub fn start_nodes(&self) -> &[Value] {
        &self.start_nodes
    }
    pub fn set_edges(&mut self, m: Map<String, Value>) {
        self.edges = m;
    }
    pub fn set_stream_edges(&mut self, m: Map<String, Value>) {
        self.stream_edges = m;
    }
    pub fn set_comp_configs(&mut self, m: Map<String, Value>) {
        self.comp_configs = m;
    }
    pub fn set_start_nodes(&mut self, v: Vec<Value>) {
        self.start_nodes = v;
    }
}
