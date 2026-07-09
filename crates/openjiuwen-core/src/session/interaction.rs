use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Interactive input — user feedback for interrupted workflows/tools.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractiveInput {
    #[serde(default)]
    user_inputs: HashMap<String, String>,
    #[serde(default)]
    raw_inputs: Option<serde_json::Value>,
}

impl InteractiveInput {
    pub fn new() -> Self {
        Self {
            user_inputs: HashMap::new(),
            raw_inputs: None,
        }
    }

    pub fn from_raw(raw: &str) -> Self {
        Self {
            user_inputs: HashMap::new(),
            raw_inputs: Some(serde_json::Value::String(raw.to_string())),
        }
    }

    pub fn update(&mut self, component_id: &str, value: &str) {
        self.user_inputs.insert(component_id.to_string(), value.to_string());
    }

    pub fn user_inputs(&self) -> &HashMap<String, String> {
        &self.user_inputs
    }

    pub fn raw_inputs(&self) -> Option<&serde_json::Value> {
        self.raw_inputs.as_ref()
    }
}
