use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Session configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    envs: HashMap<String, serde_json::Value>,
}

impl Config {
    pub fn new() -> Self {
        Self { envs: HashMap::new() }
    }

    pub fn set_env(&mut self, key: &str, value: serde_json::Value) {
        self.envs.insert(key.to_string(), value);
    }

    pub fn get_env(&self, key: &str) -> Option<&serde_json::Value> {
        self.envs.get(key)
    }

    pub fn get_envs(&self) -> &HashMap<String, serde_json::Value> {
        &self.envs
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_new_empty() {
        let config = Config::new();
        assert!(config.get_envs().is_empty());
    }

    #[test]
    fn config_set_get_env() {
        let mut config = Config::new();
        config.set_env("key", serde_json::json!("value"));
        assert_eq!(config.get_env("key").unwrap(), &serde_json::json!("value"));
        assert!(config.get_env("missing").is_none());
    }
}
