use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

/// Agent-config metadata — the (id, name, event) triple Java carries in
/// `Config.MetadataLike`. The agent ID/name used by `AgentSession::agent_id()`
/// is read from here (Java: `config.getAgentConfig() instanceof MetadataLike`).
///
/// Mirrors Java `com.openjiuwen.core.session.config.Config.MetadataLike`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentConfigMeta {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
}

impl AgentConfigMeta {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_id_name(id: &str, name: &str) -> Self {
        Self {
            id: Some(id.to_string()),
            name: Some(name.to_string()),
            event: None,
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn event(&self) -> Option<&str> {
        self.event.as_deref()
    }
}

/// Session configuration holding environment variables and agent-config metadata.
///
/// Mirrors Java `com.openjiuwen.core.session.config.Config`. The Java class
/// also carries workflow-configs / callback-metadata / a thread-local
/// workflow-session-vars override; those are bound to Java's
/// reflection-driven callback registry and workflow subsystem (deferred to a
/// later step). For the session high-level layer, only envs + agent-config
/// matter: `AgentSessionApi` reads envs via `get_env`, `AgentSession` reads the
/// agent id from `agent_config()`.
///
/// Interior mutability (`Mutex`) lets the host set envs at runtime while the
/// session hands out shared `&Config` reads — matching Java's
/// `ConcurrentHashMap`-backed `Config` which is mutated from any thread.
/// Read paths clone out of the lock so no borrow crosses an `await`.
pub struct Config {
    envs: Mutex<HashMap<String, serde_json::Value>>,
    agent_config: Mutex<Option<AgentConfigMeta>>,
}

// Manual Debug/Clone: Mutex fields don't derive.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let envs = self.envs.lock().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("Config")
            .field("envs_count", &envs)
            .field("agent_config", &self.agent_config())
            .finish()
    }
}

impl Clone for Config {
    fn clone(&self) -> Self {
        let envs = self.envs.lock().map(|m| m.clone()).unwrap_or_default();
        let agent_config = self.agent_config.lock().map(|m| m.clone()).unwrap_or(None);
        Self {
            envs: Mutex::new(envs),
            agent_config: Mutex::new(agent_config),
        }
    }
}

impl Config {
    pub fn new() -> Self {
        Self {
            envs: Mutex::new(HashMap::new()),
            agent_config: Mutex::new(None),
        }
    }

    /// Set a single env var.
    pub fn set_env(&self, key: &str, value: serde_json::Value) {
        if let Ok(mut m) = self.envs.lock() {
            m.insert(key.to_string(), value);
        }
    }

    /// Bulk-set env vars (merges, overwriting existing keys).
    /// Mirrors Java `Config.setEnvs(Map<String,Object>)`.
    pub fn set_envs(&self, envs: &HashMap<String, serde_json::Value>) {
        if let Ok(mut m) = self.envs.lock() {
            for (k, v) in envs {
                m.insert(k.clone(), v.clone());
            }
        }
    }

    /// Get an env var by key (None if absent).
    pub fn get_env(&self, key: &str) -> Option<serde_json::Value> {
        self.envs.lock().ok().and_then(|m| m.get(key).cloned())
    }

    /// Get an env var by key with a default (mirrors `getEnv(key, defaultValue)`).
    pub fn get_env_or(&self, key: &str, default: serde_json::Value) -> serde_json::Value {
        self.get_env(key).unwrap_or(default)
    }

    /// A snapshot copy of all env vars (mirrors `getEnvs()` returning a fresh
    /// `HashMap`).
    pub fn get_envs(&self) -> HashMap<String, serde_json::Value> {
        self.envs.lock().map(|m| m.clone()).unwrap_or_default()
    }

    /// Set the agent-config metadata.
    pub fn set_agent_config(&self, meta: AgentConfigMeta) {
        if let Ok(mut m) = self.agent_config.lock() {
            *m = Some(meta);
        }
    }

    /// Get the agent-config metadata (cloned).
    pub fn agent_config(&self) -> Option<AgentConfigMeta> {
        self.agent_config.lock().ok().and_then(|m| m.clone())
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
        let config = Config::new();
        config.set_env("key", serde_json::json!("value"));
        assert_eq!(config.get_env("key").unwrap(), serde_json::json!("value"));
        assert!(config.get_env("missing").is_none());
    }

    #[test]
    fn config_set_envs_bulk_merges() {
        let config = Config::new();
        config.set_env("a", serde_json::json!(1));
        let mut batch = HashMap::new();
        batch.insert("b".to_string(), serde_json::json!(2));
        batch.insert("a".to_string(), serde_json::json!(99));
        config.set_envs(&batch);
        let envs = config.get_envs();
        assert_eq!(envs["a"], serde_json::json!(99));
        assert_eq!(envs["b"], serde_json::json!(2));
    }

    #[test]
    fn config_get_env_or_default() {
        let config = Config::new();
        assert_eq!(
            config.get_env_or("missing", serde_json::json!("def")),
            serde_json::json!("def")
        );
        config.set_env("present", serde_json::json!("val"));
        assert_eq!(
            config.get_env_or("present", serde_json::json!("def")),
            serde_json::json!("val")
        );
    }

    #[test]
    fn config_agent_config_roundtrip() {
        let config = Config::new();
        assert!(config.agent_config().is_none());
        config.set_agent_config(AgentConfigMeta::with_id_name("agent-1", "demo"));
        let meta = config.agent_config().expect("set");
        assert_eq!(meta.id(), Some("agent-1"));
        assert_eq!(meta.name(), Some("demo"));
    }

    #[test]
    fn config_clone_preserves_envs() {
        let config = Config::new();
        config.set_env("k", serde_json::json!("v"));
        let cloned = config.clone();
        assert_eq!(cloned.get_env("k").unwrap(), serde_json::json!("v"));
    }
}
