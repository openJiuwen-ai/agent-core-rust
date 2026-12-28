//! Migrated from Java `agent-core-contract/.../mcp/McpConfigContractTest.java`.
//!
//! Rust differences:
//! - `McpServerConfig` has public fields and no builder/`toBuilder`; `clone()`
//!   is the copy path.
//! - `McpServerConfigUtils::normalize_identity` and `same_connection_config`
//!   are crate-internal in Rust (`tools::mcp` is private behind the facade) and
//!   therefore cannot be called by a black-box integration test. Their behavior
//!   is already covered by unit tests in
//!   `crates/core/src/tools/mcp/mcp_server_config_utils.rs`.
//! - `server_path` and identity fields are non-optional `String`; Java's null
//!   defaults are represented by empty strings in Rust.

use std::collections::HashMap;

use openjiuwen_core::tools::{McpServerConfig, NO_TIMEOUT};
use serde_json::json;

fn base_config() -> McpServerConfig {
    McpServerConfig {
        server_id: "id-1".to_string(),
        server_name: "demo".to_string(),
        server_path: "http://127.0.0.1:9000/mcp".to_string(),
        client_type: "sse".to_string(),
        params: HashMap::from([("k".to_string(), json!("v"))]),
        auth_headers: HashMap::from([("Authorization".to_string(), "token".to_string())]),
        auth_query_params: HashMap::from([("q".to_string(), "1".to_string())]),
        verify_ssl: true,
        ssl_cert: Some("/tmp/cert.pem".to_string()),
    }
}

#[test]
fn deserialized_defaults_are_usable() {
    let config: McpServerConfig = serde_json::from_value(json!({
        "server_id": "srv-1",
        "server_name": "srv-1",
        "server_path": ""
    }))
    .unwrap();
    assert!(!config.server_id.is_empty());
    assert_eq!(config.client_type, "sse");
    assert!(config.verify_ssl);
    assert!(config.params.is_empty());
    assert!(config.auth_headers.is_empty());
    assert!(config.auth_query_params.is_empty());
    assert!(config.ssl_cert.is_none());
    assert_eq!(NO_TIMEOUT, -1.0);
}

#[test]
fn clone_preserves_values_and_allows_field_override() {
    let original = base_config();
    let mut copy = original.clone();
    copy.server_id = "srv-2".to_string();

    assert_eq!(copy.server_id, "srv-2");
    assert_eq!(copy.server_name, "demo");
    assert_eq!(copy.server_path, "http://127.0.0.1:9000/mcp");
    assert_eq!(copy.client_type, "sse");
    assert_eq!(copy.params.get("k"), Some(&json!("v")));
    assert_eq!(
        copy.auth_headers.get("Authorization").map(String::as_str),
        Some("token")
    );
    assert_eq!(copy.auth_query_params.get("q").map(String::as_str), Some("1"));
    assert!(copy.verify_ssl);
    assert_eq!(copy.ssl_cert.as_deref(), Some("/tmp/cert.pem"));
}

#[test]
fn serde_round_trip_preserves_connection_fields() {
    let original = base_config();
    let encoded = serde_json::to_value(&original).unwrap();
    let decoded: McpServerConfig = serde_json::from_value(encoded.clone()).unwrap();

    assert_eq!(decoded.server_id, original.server_id);
    assert_eq!(decoded.server_name, original.server_name);
    assert_eq!(decoded.server_path, original.server_path);
    assert_eq!(decoded.client_type, original.client_type);
    assert_eq!(decoded.params, original.params);
    assert_eq!(decoded.auth_headers, original.auth_headers);
    assert_eq!(decoded.auth_query_params, original.auth_query_params);
    assert_eq!(decoded.verify_ssl, original.verify_ssl);
    assert_eq!(decoded.ssl_cert, original.ssl_cert);
    assert_eq!(encoded["verify_ssl"], json!(true));
}
