//! SpawnAgentConfig + ClassAgentSpawnConfig + SpawnAgentConfigs + SpawnConfig.
//!
//! Rust port of Java `SpawnAgentConfig.java` / `ClassAgentSpawnConfig.java` /
//! `SpawnAgentConfigs.java`. Java models this as `ClassAgentSpawnConfig
//! extends SpawnAgentConfig`; rust uses a single flat struct (all fields
//! optional) since the wire payload is a flat JSON map and the only
//! "polymorphism" is `agent_kind` dispatch.
//!
//! Two-route note (B1): the **parent** (`SpawnProcesses`) forwards the
//! `agent_config` as an opaque [`serde_json::Value`] (no parse/reserialize, so
//! no extra-field loss); this struct is what the **child** parses to extract
//! `agent_class` / `init_kwargs` (java route) or `agent_type` / `init_kwargs`
//! (rust route).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::runner::config::RunnerConfig;

use super::message::SpawnAgentKind;

/// Spawn lifecycle config (Java `SpawnConfig.java`). Field defaults match
/// Java's `@Builder.Default` values (`healthCheckInterval=5.0`,
/// `shutdownTimeout=10.0`, `healthCheckTimeout=3.0`). Serialized with camelCase
/// keys to match the java wire format.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnConfig {
    #[serde(default = "default_health_check_interval", rename = "healthCheckInterval")]
    pub health_check_interval: f64,
    #[serde(default = "default_shutdown_timeout", rename = "shutdownTimeout")]
    pub shutdown_timeout: f64,
    #[serde(default = "default_health_check_timeout", rename = "healthCheckTimeout")]
    pub health_check_timeout: f64,
}

fn default_health_check_interval() -> f64 {
    5.0
}
fn default_shutdown_timeout() -> f64 {
    10.0
}
fn default_health_check_timeout() -> f64 {
    3.0
}

impl Default for SpawnConfig {
    fn default() -> Self {
        Self {
            health_check_interval: default_health_check_interval(),
            shutdown_timeout: default_shutdown_timeout(),
            health_check_timeout: default_health_check_timeout(),
        }
    }
}

impl SpawnConfig {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Flat spawn-agent config (Java `SpawnAgentConfig`, with `ClassAgentSpawnConfig`'s
/// extra fields inlined). `agent_type` is the B1 rust-binary route's selector.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpawnAgentConfig {
    #[serde(rename = "agent_kind", default, skip_serializing_if = "Option::is_none")]
    pub agent_kind: Option<SpawnAgentKind>,
    #[serde(rename = "runner_config", default, skip_serializing_if = "Option::is_none")]
    pub runner_config: Option<RunnerConfig>,
    #[serde(rename = "logging_config", default, skip_serializing_if = "Option::is_none")]
    pub logging_config: Option<Value>,
    #[serde(rename = "session_id", default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub payload: Map<String, Value>,
    /// CLASS_AGENT: java module/class + ctor kwargs.
    #[serde(rename = "agent_module", default, skip_serializing_if = "Option::is_none")]
    pub agent_module: Option<String>,
    #[serde(rename = "agent_class", default, skip_serializing_if = "Option::is_none")]
    pub agent_class: Option<String>,
    #[serde(rename = "init_kwargs", default, skip_serializing_if = "Map::is_empty")]
    pub init_kwargs: Map<String, Value>,
    /// RUST_AGENT (B1): selects a [`super::builder::SpawnAgentBuilder`] by name.
    #[serde(rename = "agent_type", default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
}

/// Java `ClassAgentSpawnConfig` is a subclass; in rust it is the same flat
/// struct (constructed via [`SpawnAgentConfig::new_class`]). The alias keeps
/// the public API name for callers/JNI that reference it.
pub type ClassAgentSpawnConfig = SpawnAgentConfig;

impl SpawnAgentConfig {
    /// Build a CLASS_AGENT config (java FQN route). Mirrors Java
    /// `ClassAgentSpawnConfig(module, agentClass, initKwargs)` ctor which sets
    /// `agentKind = CLASS_AGENT`.
    pub fn new_class(
        agent_module: Option<String>,
        agent_class: String,
        init_kwargs: Map<String, Value>,
    ) -> Self {
        Self {
            agent_kind: Some(SpawnAgentKind::ClassAgent),
            agent_module,
            agent_class: Some(agent_class),
            init_kwargs,
            ..Default::default()
        }
    }

    /// Build a RUST_AGENT config (B1 rust-binary route).
    pub fn new_rust(agent_type: String, init_kwargs: Map<String, Value>) -> Self {
        Self {
            agent_kind: Some(SpawnAgentKind::RustAgent),
            agent_type: Some(agent_type),
            init_kwargs,
            ..Default::default()
        }
    }

    /// Resolve the java FQN to load (Java `ChildProcess.resolveClassName`):
    /// if `agent_class` already contains `.` it is the FQN; else prefix with
    /// `agent_module.`. Returns `None` if no `agent_class`.
    pub fn resolve_class_name(&self) -> Option<String> {
        let class = self.agent_class.as_deref()?;
        if class.contains('.') {
            return Some(class.to_string());
        }
        match &self.agent_module {
            Some(m) if !m.trim().is_empty() => Some(format!("{m}.{class}")),
            _ => Some(class.to_string()),
        }
    }

    /// Whether this config targets the rust-binary route (B1).
    pub fn is_rust_agent(&self) -> bool {
        self.agent_kind == Some(SpawnAgentKind::RustAgent) || self.agent_type.is_some()
    }

    /// Serialize to the wire payload map (Java `SpawnAgentConfig.toPayload` /
    /// `ClassAgentSpawnConfig.toPayload`). Only non-empty fields are emitted,
    /// matching Java's `@JsonInclude(NON_NULL)` / `NON_EMPTY`.
    pub fn to_payload(&self) -> Map<String, Value> {
        let mut result = Map::new();
        if let Some(k) = self.agent_kind {
            result.insert("agent_kind".into(), Value::String(k.value().into()));
        }
        if let Some(rc) = &self.runner_config {
            if let Ok(v) = serde_json::to_value(rc) {
                result.insert("runner_config".into(), v);
            }
        }
        if let Some(lc) = &self.logging_config {
            result.insert("logging_config".into(), lc.clone());
        }
        if let Some(sid) = &self.session_id {
            result.insert("session_id".into(), Value::String(sid.clone()));
        }
        if !self.payload.is_empty() {
            result.insert("payload".into(), Value::Object(self.payload.clone()));
        }
        if let Some(m) = &self.agent_module {
            result.insert("agent_module".into(), Value::String(m.clone()));
        }
        if let Some(c) = &self.agent_class {
            result.insert("agent_class".into(), Value::String(c.clone()));
        }
        if !self.init_kwargs.is_empty() {
            result.insert("init_kwargs".into(), Value::Object(self.init_kwargs.clone()));
        }
        if let Some(t) = &self.agent_type {
            result.insert("agent_type".into(), Value::String(t.clone()));
        }
        result
    }

    /// `payload` or an empty map (Java `requirePayload` /
    /// `Objects.requireNonNullElseGet(payload, LinkedHashMap::new)`).
    pub fn require_payload(&self) -> &Map<String, Value> {
        &self.payload
    }
}

/// `SpawnAgentConfigs` (Java): parse a payload map into a config. Java
/// dispatches on `agent_kind` to pick `ClassAgentSpawnConfig` vs
/// `SpawnAgentConfig`; the rust flat struct makes this a plain deserialize.
pub struct SpawnAgentConfigs;

impl SpawnAgentConfigs {
    /// Parse `payload` into a [`SpawnAgentConfig`] (Java
    /// `parseSpawnAgentConfig(Map)`). Unknown `agent_kind` values are tolerated
    /// (left as `None`) rather than throwing, so a malformed payload surfaces
    /// as a routing error downstream rather than a parse panic.
    pub fn parse(payload: &Value) -> SpawnAgentConfig {
        // Deserialize through a Value to tolerate extra/unknown keys (Java's
        // @JsonAnySetter captures them; we drop them - the child only needs the
        // known fields, and the parent forwards the raw Value anyway).
        serde_json::from_value::<SpawnAgentConfig>(payload.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_class_agent_config() {
        let v = serde_json::json!({
            "agent_kind": "class_agent",
            "agent_module": "com.example",
            "agent_class": "MyAgent",
            "init_kwargs": {"k": "v"},
            "session_id": "s1"
        });
        let cfg = SpawnAgentConfigs::parse(&v);
        assert_eq!(cfg.agent_kind, Some(SpawnAgentKind::ClassAgent));
        assert_eq!(cfg.resolve_class_name().as_deref(), Some("com.example.MyAgent"));
        assert_eq!(cfg.init_kwargs.get("k").unwrap(), "v");
        assert!(!cfg.is_rust_agent());
    }

    #[test]
    fn parse_rust_agent_config() {
        let v = serde_json::json!({
            "agent_kind": "rust_agent",
            "agent_type": "react",
            "init_kwargs": {"model": "gpt"}
        });
        let cfg = SpawnAgentConfigs::parse(&v);
        assert!(cfg.is_rust_agent());
        assert_eq!(cfg.agent_type.as_deref(), Some("react"));
    }

    #[test]
    fn resolve_class_name_fqn_passthrough() {
        let cfg = SpawnAgentConfig::new_class(None, "com.foo.Bar".into(), Map::new());
        assert_eq!(cfg.resolve_class_name().as_deref(), Some("com.foo.Bar"));
    }

    #[test]
    fn to_payload_roundtrip_class() {
        let cfg = SpawnAgentConfig::new_class(
            Some("com.example".into()),
            "MyAgent".into(),
            serde_json::from_str(r#"{"a":1}"#).unwrap(),
        );
        let p = cfg.to_payload();
        assert_eq!(p["agent_kind"], "class_agent");
        assert_eq!(p["agent_module"], "com.example");
        assert_eq!(p["agent_class"], "MyAgent");
        assert_eq!(p["init_kwargs"]["a"], 1);
    }

    #[test]
    fn to_payload_omits_empty() {
        let cfg = SpawnAgentConfig::default();
        let p = cfg.to_payload();
        assert!(p.is_empty(), "default config should serialize to empty payload");
    }

    #[test]
    fn spawn_config_defaults_match_java() {
        let c = SpawnConfig::default();
        assert_eq!(c.health_check_interval, 5.0);
        assert_eq!(c.shutdown_timeout, 10.0);
        assert_eq!(c.health_check_timeout, 3.0);
    }

    #[test]
    fn spawn_config_serializes_camel_case_keys() {
        let c = SpawnConfig::default();
        let v: Value = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(v["healthCheckInterval"], 5.0);
        assert_eq!(v["shutdownTimeout"], 10.0);
        assert_eq!(v["healthCheckTimeout"], 3.0);
    }
}
