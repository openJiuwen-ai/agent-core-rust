//! A2A client C ABI surface — handle-less by design.
//!
//! After 线 A, the remote-agent lifecycle lives entirely inside the core attach
//! entry (`remote_agent_access::attach_remote_a2a_agent` owns card discovery,
//! client construction, dedup/update by `device_id`, and registration), so
//! there is no separate client handle to `new`/`update`/`close`/`free` here —
//! those operations collapse into `attach` / `detach`. Every call `block_on`s
//! the core async entry on the shared tokio runtime
//! ([`crate::runtime::shared_runtime`]); like the agent invoke path, these
//! functions must not be called from a tokio runtime worker thread.

use openjiuwen_core::a2a::client::discovery::card::well_known_agent_card_resolver::fetch_well_known_agent_card_with_tls;
use openjiuwen_core::remote_agent_access::{
    attach_remote_a2a_agent, detach_remote_a2a_agent, RemoteA2aAttachConfig,
};

use crate::runtime::shared_runtime;

/// Parse the attach config JSON (`RemoteA2aAttachConfig`; `endpoint` required,
/// the rest optional — see the header for the field list).
pub fn parse_attach_config(config: serde_json::Value) -> Result<RemoteA2aAttachConfig, String> {
    serde_json::from_value(config).map_err(|e| format!("invalid a2a attach config: {e}"))
}

/// Attach a remote A2A agent; returns the resolved agent id.
pub fn attach(config: RemoteA2aAttachConfig) -> Result<String, String> {
    shared_runtime()
        .block_on(attach_remote_a2a_agent(config))
        .map_err(|e| e.message().to_string())
}

/// Detach a remote A2A agent (unregister + cleanup in the core registry).
pub fn detach(agent_id: &str) -> Result<(), String> {
    if agent_id.trim().is_empty() {
        return Err("a2a client detach: agent_id must not be empty".to_string());
    }
    shared_runtime()
        .block_on(detach_remote_a2a_agent(agent_id))
        .map_err(|e| e.message().to_string())
}

/// Fetch a remote agent card from the well-known URI without registering
/// anything. Returns the raw card JSON bytes. TLS settings are the core
/// defaults (verify on, no extra CA); per-agent TLS/auth rides on the attach
/// config instead.
pub fn discover_card(endpoint: &str) -> Result<Vec<u8>, String> {
    let endpoint = endpoint.trim();
    if endpoint.is_empty() {
        return Err("a2a client discover_card: endpoint must not be empty".to_string());
    }
    shared_runtime()
        .block_on(fetch_well_known_agent_card_with_tls(
            endpoint, None, None, 0, true, None,
        ))
        .map(|body| body.into_bytes())
        .map_err(|e| e.message().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_attach_config_reads_fields() {
        let config = parse_attach_config(serde_json::json!({
            "endpoint": "http://h:1",
            "device_id": "dev-1",
            "verify_ssl": false,
        }))
        .unwrap();
        assert_eq!(config.endpoint, "http://h:1");
        assert_eq!(config.device_id.as_deref(), Some("dev-1"));
        assert!(!config.verify_ssl);
    }

    #[test]
    fn parse_attach_config_defaults_and_rejects_bad_shapes() {
        let config = parse_attach_config(serde_json::json!({"endpoint": "http://h:1"})).unwrap();
        assert!(config.verify_ssl, "verify_ssl defaults to true");
        assert!(config.card_path.is_none());
        assert!(config.agent_id.is_none());
        // `endpoint` is required and must be a string.
        assert!(parse_attach_config(serde_json::json!({})).is_err());
        assert!(parse_attach_config(serde_json::json!({"endpoint": 1})).is_err());
        assert!(parse_attach_config(serde_json::json!([])).is_err());
    }

    #[test]
    fn attach_rejects_blank_endpoint_without_network() {
        let config = parse_attach_config(serde_json::json!({"endpoint": "  "})).unwrap();
        assert!(attach(config).is_err());
    }

    #[test]
    fn detach_rejects_blank_and_unknown_ids() {
        assert!(detach("  ").is_err());
        assert!(detach("capi-test-no-such-agent").is_err());
    }

    #[test]
    fn discover_card_rejects_blank_endpoint() {
        assert!(discover_card("  ").is_err());
    }
}
