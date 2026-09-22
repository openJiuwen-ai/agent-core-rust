use std::sync::Mutex;

use openjiuwen_core::workflow::{WorkflowConfig, WorkflowSpec};
use serde_json::{json, Map, Value};

/// C ABI handle for the workflow configuration types currently implemented by
/// openjiuwen-core.  This is deliberately a configuration builder; the actual
/// workflow execution engine is not part of the Rust core yet.
pub struct OpenJiuwenWorkflow {
    config: Mutex<WorkflowConfig>,
}

impl OpenJiuwenWorkflow {
    pub fn from_json(value: Value) -> Result<Self, String> {
        let mut config = WorkflowConfig::new();
        if !value.is_null() {
            let object = value
                .as_object()
                .ok_or_else(|| "workflow config must be a JSON object".to_string())?;
            if let Some(card) = object.get("card") {
                config.set_card(card.clone());
            }
            if let Some(depth) = object.get("workflow_max_nesting_depth") {
                let depth = depth
                    .as_i64()
                    .ok_or_else(|| "workflow_max_nesting_depth must be an integer".to_string())?;
                let depth = i32::try_from(depth)
                    .map_err(|_| "workflow_max_nesting_depth is out of range".to_string())?;
                config.set_workflow_max_nesting_depth(depth);
            }
            if let Some(spec) = object.get("spec") {
                config.set_spec(spec_from_json(spec)?);
            }
        }
        Ok(Self {
            config: Mutex::new(config),
        })
    }

    pub fn add_component(&self, component: Value) -> Result<(), String> {
        let object = component
            .as_object()
            .ok_or_else(|| "component config must be a JSON object".to_string())?;
        let id = ["id", "component_id", "name"]
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_str))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                "component config requires a non-empty id, component_id, or name".to_string()
            })?
            .to_string();
        let mut config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        let mut components = config.spec().comp_configs().clone();
        components.insert(id, component);
        config.spec_mut().set_comp_configs(components);
        Ok(())
    }

    pub fn add_connect(&self, source: String, target: String) -> Result<(), String> {
        self.add_edge(source, json!({"target": target}))
    }

    pub fn add_condition_connect(
        &self,
        source: String,
        target: String,
        condition: String,
    ) -> Result<(), String> {
        self.add_edge(source, json!({"target": target, "condition": condition}))
    }

    fn add_edge(&self, source: String, edge: Value) -> Result<(), String> {
        if source.is_empty() {
            return Err("edge source must not be empty".to_string());
        }
        if edge
            .get("target")
            .and_then(Value::as_str)
            .is_some_and(str::is_empty)
        {
            return Err("edge target must not be empty".to_string());
        }
        let mut config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        let mut edges = config.spec().edges().clone();
        match edges.entry(source) {
            serde_json::map::Entry::Vacant(entry) => {
                entry.insert(Value::Array(vec![edge]));
            }
            serde_json::map::Entry::Occupied(mut entry) => match entry.get_mut() {
                Value::Array(items) => items.push(edge),
                previous => {
                    let old = std::mem::replace(previous, Value::Null);
                    *previous = Value::Array(vec![old, edge]);
                }
            },
        }
        config.spec_mut().set_edges(edges);
        Ok(())
    }

    pub fn to_json(&self) -> Result<Value, String> {
        let config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        Ok(json!({
            "card": config.card().cloned().unwrap_or(Value::Null),
            "spec": spec_to_json(config.spec()),
            "workflow_max_nesting_depth": config.workflow_max_nesting_depth(),
        }))
    }
}

fn object_field(object: &Map<String, Value>, name: &str) -> Result<Map<String, Value>, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(value)) => Ok(value.clone()),
        Some(_) => Err(format!("workflow spec {name} must be a JSON object")),
    }
}

fn spec_from_json(value: &Value) -> Result<WorkflowSpec, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "workflow spec must be a JSON object".to_string())?;
    let mut spec = WorkflowSpec::new();
    spec.set_edges(object_field(object, "edges")?);
    spec.set_stream_edges(object_field(object, "stream_edges")?);
    spec.set_comp_configs(object_field(object, "comp_configs")?);
    if let Some(start_nodes) = object.get("start_nodes") {
        spec.set_start_nodes(
            start_nodes
                .as_array()
                .ok_or_else(|| "workflow spec start_nodes must be an array".to_string())?
                .clone(),
        );
    }
    Ok(spec)
}

fn spec_to_json(spec: &WorkflowSpec) -> Value {
    json!({
        "edges": spec.edges(),
        "stream_edges": spec.stream_edges(),
        "comp_configs": spec.comp_configs(),
        "start_nodes": spec.start_nodes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_components_and_edges() {
        let workflow = OpenJiuwenWorkflow::from_json(json!({
            "card": {"id": "wf"},
            "workflow_max_nesting_depth": 20
        }))
        .unwrap();
        workflow
            .add_component(json!({"id": "source", "type": "input"}))
            .unwrap();
        workflow
            .add_component(json!({"component_id": "sink", "type": "output"}))
            .unwrap();
        workflow
            .add_connect("source".into(), "sink".into())
            .unwrap();
        workflow
            .add_condition_connect("source".into(), "sink".into(), "ok".into())
            .unwrap();

        let value = workflow.to_json().unwrap();
        assert_eq!(value["workflow_max_nesting_depth"], 10);
        assert_eq!(value["spec"]["comp_configs"]["source"]["type"], "input");
        assert_eq!(
            value["spec"]["edges"]["source"].as_array().unwrap().len(),
            2
        );
    }
}
