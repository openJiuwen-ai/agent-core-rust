//! Legacy schema POJOs. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.schema` (`PluginSchema`,
//! `WorkflowSchema`). Pure data contracts (Lombok `@Data`/`@Builder` in java);
//! ported as serde structs with builder-style defaults. No logic.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Legacy plugin schema. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.schema.PluginSchema`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginSchema {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub inputs: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub plugin_id: String,
}

impl Default for PluginSchema {
    fn default() -> Self {
        Self {
            id: String::new(),
            version: String::new(),
            name: String::new(),
            description: String::new(),
            inputs: HashMap::new(),
            plugin_id: String::new(),
        }
    }
}

impl PluginSchema {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Legacy workflow schema. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.schema.WorkflowSchema`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkflowSchema {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub inputs: HashMap<String, serde_json::Value>,
}

impl Default for WorkflowSchema {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            version: String::new(),
            inputs: HashMap::new(),
        }
    }
}

impl WorkflowSchema {
    pub fn new() -> Self {
        Self::default()
    }
}
