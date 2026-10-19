//! Runner configuration - `RunnerConfig` + `DistributedConfig` +
//! `MessageQueueConfig` + `MessageQueueType`.
//!
//! Mirrors Java `com.openjiuwen.core.runner.{RunnerConfig, DistributedConfig,
//! MessageQueueConfig, MessageQueueType}`. These are pure config data shapes
//! (serde-able, builder-friendly) consumed by the Runner facade and the
//! distributed/remote-client subsystems. The Java `RunnerConfig` also carries
//! SPI maps for checkpointer / kv / vector / object-storage configs (generic
//! `Map<String,Object>`); those are preserved as `serde_json::Value` maps so a
//! host can round-trip them without core knowing the provider shapes.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Message-queue backend type.
///
/// Mirrors Java `MessageQueueType` (PULSAR / FAKE). Rust adds `Redis` since
/// the rust KV store already speaks redis; the Java enum is open to extension
/// via string value, so an extra variant is forward-compatible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageQueueType {
    Pulsar,
    Fake,
    Redis,
}

impl MessageQueueType {
    pub fn as_str(&self) -> &'static str {
        match self {
            MessageQueueType::Pulsar => "pulsar",
            MessageQueueType::Fake => "fake",
            MessageQueueType::Redis => "redis",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "pulsar" => Some(MessageQueueType::Pulsar),
            "fake" => Some(MessageQueueType::Fake),
            "redis" => Some(MessageQueueType::Redis),
            _ => None,
        }
    }
}

impl Default for MessageQueueType {
    fn default() -> Self {
        MessageQueueType::Pulsar
    }
}

/// Pulsar-specific config (opaque JSON - host fills in broker URLs etc.).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PulsarConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extras: Option<serde_json::Value>,
}

/// Message-queue configuration.
///
/// Mirrors Java `MessageQueueConfig` (`type` + `pulsarConfig`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageQueueConfig {
    /// Wire key is `type` (java `MessageQueueConfig.type`) — the rust `type_`
    /// ident must not leak into the JSON, same convention as the `OutputSchema`
    /// type in `session::stream`.
    #[serde(rename = "type", default = "default_mq_type")]
    pub type_: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulsar_config: Option<PulsarConfig>,
}

fn default_mq_type() -> String {
    MessageQueueType::Pulsar.as_str().to_string()
}

impl Default for MessageQueueConfig {
    fn default() -> Self {
        Self {
            type_: MessageQueueType::Pulsar.as_str().to_string(),
            pulsar_config: None,
        }
    }
}

impl MessageQueueConfig {
    pub fn new(mq_type: MessageQueueType) -> Self {
        Self {
            type_: mq_type.as_str().to_string(),
            pulsar_config: None,
        }
    }

    pub fn mq_type(&self) -> MessageQueueType {
        MessageQueueType::from_str(&self.type_).unwrap_or_default()
    }
}

/// Distributed-system configuration.
///
/// Mirrors Java `DistributedConfig`: request timeout, max concurrency, the
/// nested message-queue config, and the agent/reply topic templates. The
/// templates carry `{agent_id}` / `{version}` / `{instance_id}` placeholders
/// resolved by `agent_topic` / `reply_topic`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributedConfig {
    #[serde(default = "default_request_timeout")]
    pub request_timeout: f64,
    #[serde(default = "default_max_concurrency")]
    pub max_request_concurrency: u32,
    #[serde(default)]
    pub message_queue_config: MessageQueueConfig,
    #[serde(default = "default_agent_topic_template")]
    pub agent_topic_template: String,
    #[serde(default = "default_reply_topic_template")]
    pub reply_topic_template: String,
}

fn default_request_timeout() -> f64 {
    30.0
}
fn default_max_concurrency() -> u32 {
    10000
}
fn default_agent_topic_template() -> String {
    "openjiuwen.single_agent.{agent_id}.{version}".to_string()
}
fn default_reply_topic_template() -> String {
    "openjiuwen.reply.runner.{instance_id}".to_string()
}

impl Default for DistributedConfig {
    fn default() -> Self {
        Self {
            request_timeout: default_request_timeout(),
            max_request_concurrency: default_max_concurrency(),
            message_queue_config: MessageQueueConfig::default(),
            agent_topic_template: default_agent_topic_template(),
            reply_topic_template: default_reply_topic_template(),
        }
    }
}

impl DistributedConfig {
    /// Agent-topic template, optionally prefixed with `env_prefix`.
    /// Mirrors Java `getAgentTopicTemplate(envPrefix)`.
    pub fn agent_topic_template_with_prefix(&self, env_prefix: &str) -> String {
        if env_prefix.is_empty() {
            self.agent_topic_template.clone()
        } else {
            format!("{}.{}", env_prefix, self.agent_topic_template)
        }
    }

    /// Reply-topic template, optionally prefixed.
    pub fn reply_topic_template_with_prefix(&self, env_prefix: &str) -> String {
        if env_prefix.is_empty() {
            self.reply_topic_template.clone()
        } else {
            format!("{}.{}", env_prefix, self.reply_topic_template)
        }
    }

    /// Resolve the agent topic for a concrete (agent_id, version) pair.
    pub fn agent_topic(&self, agent_id: &str, version: &str, env_prefix: &str) -> String {
        self.agent_topic_template_with_prefix(env_prefix)
            .replace("{agent_id}", agent_id)
            .replace("{version}", version)
    }

    /// Resolve the reply topic for a concrete instance id.
    pub fn reply_topic(&self, instance_id: &str, env_prefix: &str) -> String {
        self.reply_topic_template_with_prefix(env_prefix)
            .replace("{instance_id}", instance_id)
    }
}

/// Runner global configuration.
///
/// Mirrors Java `RunnerConfig`. Holds distributed-mode settings, MCP server
/// configs, and SPI config maps for checkpointer / kv / vector / object
/// storage. Service adapters populate the SPI maps before the Runner starts;
/// the corresponding Factory classes consume them to build provider instances.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerConfig {
    #[serde(default = "default_distributed_mode")]
    pub distributed_mode: bool,
    #[serde(default)]
    pub distributed_config: DistributedConfig,
    #[serde(default)]
    pub env_prefix: String,
    #[serde(default = "default_instance_id")]
    pub instance_id: String,
    /// Checkpointer config (generic map: "type" -> String, "conf" -> Map).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpointer_config: Option<HashMap<String, serde_json::Value>>,
    /// MCP server configs (opaque - host decodes).
    #[serde(default)]
    pub mcp_servers: Vec<serde_json::Value>,
    /// KV store config ("type" + "conf").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv_store_config: Option<HashMap<String, serde_json::Value>>,
    /// Vector store config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector_store_config: Option<HashMap<String, serde_json::Value>>,
    /// Object storage config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_storage_config: Option<HashMap<String, serde_json::Value>>,
}

fn default_distributed_mode() -> bool {
    true
}
fn default_instance_id() -> String {
    Uuid::new_v4().to_string()
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self::default_config()
    }
}

impl RunnerConfig {
    /// The process-default config: non-distributed, fake MQ, 30s timeout.
    /// Mirrors Java `RunnerConfig.DEFAULT`.
    pub fn default_config() -> Self {
        let mut distributed = DistributedConfig::default();
        distributed.request_timeout = 30.0;
        distributed.message_queue_config = MessageQueueConfig::new(MessageQueueType::Fake);
        Self {
            distributed_mode: false,
            distributed_config: distributed,
            env_prefix: String::new(),
            instance_id: Uuid::new_v4().to_string(),
            checkpointer_config: None,
            mcp_servers: Vec::new(),
            kv_store_config: None,
            vector_store_config: None,
            object_storage_config: None,
        }
    }

    /// Agent topic for this config's distributed settings.
    pub fn agent_topic_template(&self) -> String {
        self.distributed_config
            .agent_topic_template_with_prefix(&self.env_prefix)
    }

    /// Reply topic for this config's distributed settings.
    pub fn reply_topic_template(&self) -> String {
        self.distributed_config
            .reply_topic_template_with_prefix(&self.env_prefix)
    }

    /// Resolve a concrete agent topic.
    pub fn agent_topic(&self, agent_id: &str, version: &str) -> String {
        self.distributed_config
            .agent_topic(agent_id, version, &self.env_prefix)
    }
}

// ---------------------------------------------------------------------------
// Process-global config (mirrors Java RunnerConfig.GLOBAL_CONFIG)
// ---------------------------------------------------------------------------

static GLOBAL_CONFIG: OnceLock<std::sync::Mutex<RunnerConfig>> = OnceLock::new();

fn global_slot() -> &'static std::sync::Mutex<RunnerConfig> {
    GLOBAL_CONFIG.get_or_init(|| std::sync::Mutex::new(RunnerConfig::default_config()))
}

/// Set the process-global runner config (mirrors `RunnerConfig.setRunnerConfig`).
pub fn set_runner_config(config: RunnerConfig) {
    if let Ok(mut slot) = global_slot().lock() {
        *slot = config;
    }
}

/// Get the process-global runner config (mirrors `RunnerConfig.getRunnerConfig`).
/// Falls back to `default_config()` if never set.
pub fn get_runner_config() -> RunnerConfig {
    global_slot()
        .lock()
        .map(|slot| slot.clone())
        .unwrap_or_else(|_| RunnerConfig::default_config())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_non_distributed_fake_mq() {
        let cfg = RunnerConfig::default_config();
        assert!(!cfg.distributed_mode);
        assert_eq!(
            cfg.distributed_config.message_queue_config.mq_type(),
            MessageQueueType::Fake
        );
        assert_eq!(cfg.distributed_config.request_timeout, 30.0);
    }

    #[test]
    fn agent_topic_resolves_placeholders() {
        let cfg = RunnerConfig::default_config();
        let topic = cfg.agent_topic("agent-1", "v1");
        assert!(topic.contains("agent-1"));
        assert!(topic.contains("v1"));
    }

    #[test]
    fn env_prefix_prepended_to_template() {
        let mut cfg = RunnerConfig::default_config();
        cfg.env_prefix = "staging".to_string();
        let t = cfg.agent_topic_template();
        assert!(t.starts_with("staging."));
    }

    #[test]
    fn message_queue_type_roundtrip() {
        assert_eq!(
            MessageQueueType::from_str("pulsar"),
            Some(MessageQueueType::Pulsar)
        );
        assert_eq!(
            MessageQueueType::from_str("FAKE"),
            Some(MessageQueueType::Fake)
        );
        assert_eq!(MessageQueueType::from_str("nope"), None);
        assert_eq!(MessageQueueType::default(), MessageQueueType::Pulsar);
    }

    #[test]
    fn config_serde_roundtrip() {
        let cfg = RunnerConfig::default_config();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: RunnerConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.distributed_mode, cfg.distributed_mode);
        assert_eq!(
            back.distributed_config.request_timeout,
            cfg.distributed_config.request_timeout
        );
        // NB: this rust->rust roundtrip cannot guard the `type` wire key — serde
        // writes and reads the same ident either way, so it stayed green while
        // the key was `type_` and java could not bind it. The literal-key
        // assertion lives in `message_queue_config_serde_uses_type_not_type_underscore`.
        assert_eq!(
            back.distributed_config.message_queue_config.mq_type(),
            cfg.distributed_config.message_queue_config.mq_type()
        );
    }

    /// Wire JSON must use `type`, not the rust `type_` ident — java
    /// `MessageQueueConfig.type` is the counterpart field. Jackson runs in
    /// strict-field mode, so a `type_` key throws
    /// `UnrecognizedPropertyException` instead of binding.
    #[test]
    fn message_queue_config_serde_uses_type_not_type_underscore() {
        let cfg = MessageQueueConfig::new(MessageQueueType::Fake);
        let v = serde_json::to_value(&cfg).unwrap();
        assert!(
            v.get("type").is_some(),
            "top-level key must be `type`, got {v}"
        );
        assert!(
            v.get("type_").is_none(),
            "must not emit rust field name type_"
        );
        assert_eq!(v["type"], "fake");
        // Inbound `type` must bind (java writes `type`).
        let back: MessageQueueConfig =
            serde_json::from_value(serde_json::json!({"type": "pulsar"})).unwrap();
        assert_eq!(back.mq_type(), MessageQueueType::Pulsar);
        // Absent key still falls back to the serde default.
        let dflt: MessageQueueConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(dflt.mq_type(), MessageQueueType::Pulsar);
    }

    #[test]
    fn global_config_set_get() {
        let mut cfg = RunnerConfig::default_config();
        cfg.env_prefix = "global-test".to_string();
        set_runner_config(cfg);
        let got = get_runner_config();
        assert_eq!(got.env_prefix, "global-test");
    }
}
