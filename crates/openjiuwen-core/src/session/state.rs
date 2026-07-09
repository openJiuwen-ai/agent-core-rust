use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Session state — key-value store for per-session data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    global: HashMap<String, serde_json::Value>,
}

impl SessionState {
    pub fn new() -> Self {
        Self { global: HashMap::new() }
    }

    pub fn update_global(&mut self, data: &HashMap<String, serde_json::Value>) {
        for (key, value) in data {
            self.global.insert(key.clone(), value.clone());
        }
    }

    pub fn get_global(&self, key: &str) -> Option<&serde_json::Value> {
        self.global.get(key)
    }

    pub fn dump(&self) -> HashMap<String, serde_json::Value> {
        self.global.clone()
    }

    pub fn clear(&mut self) {
        self.global.clear();
    }
}

impl Default for SessionState {
    fn default() -> Self {
        Self::new()
    }
}
