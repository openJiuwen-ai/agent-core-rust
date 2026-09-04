//! McpServerConfigUtils - utilities for comparing and normalizing MCP server
//! configs.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.McpServerConfigUtils`.
//! File name mirrors Java `McpServerConfigUtils.java` (snake_case).

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::tool::mcp::McpServerConfig;

/// Ensure an MCP server config has both `server_id` and `server_name`.
///
/// Mirrors Java `normalizeIdentity`:
/// - both present -> unchanged;
/// - only `server_name` -> `server_id = server_name`;
/// - only `server_id` -> `server_name = server_id`;
/// - neither present -> error.
pub fn normalize_identity(mut config: McpServerConfig) -> Result<McpServerConfig, BaseError> {
    let has_id = !config.server_id.trim().is_empty();
    let has_name = !config.server_name.trim().is_empty();
    if has_id && has_name {
        return Ok(config);
    }
    if !has_id && has_name {
        config.server_id = config.server_name.clone();
        return Ok(config);
    }
    if has_id {
        config.server_name = config.server_id.clone();
        return Ok(config);
    }
    Err(build_error(
        StatusCode::ResourceMcpServerParamInvalid,
        "reason=server_id and server_name are both missing",
    ))
}

/// Whether two configs describe the same MCP connection (excluding
/// `server_id`). Mirrors Java `sameConnectionConfig`.
pub fn same_connection_config(a: &McpServerConfig, b: &McpServerConfig) -> bool {
    a.server_path == b.server_path
        && a.client_type == b.client_type
        && a.server_name == b.server_name
        && a.params == b.params
        && a.auth_headers == b.auth_headers
        && a.auth_query_params == b.auth_query_params
        && a.verify_ssl == b.verify_ssl
        && a.ssl_cert == b.ssl_cert
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(id: &str, name: &str, path: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: id.to_string(),
            server_name: name.to_string(),
            server_path: path.to_string(),
            client_type: "streamable_http".to_string(),
            params: HashMap::new(),
            auth_headers: HashMap::new(),
            auth_query_params: HashMap::new(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn normalize_fills_missing_side() {
        let from_name = normalize_identity(cfg("", "navi", "http://x")).unwrap();
        assert_eq!(from_name.server_id, "navi");

        let from_id = normalize_identity(cfg("navi", "", "http://x")).unwrap();
        assert_eq!(from_id.server_name, "navi");

        let both = normalize_identity(cfg("a", "b", "http://x")).unwrap();
        assert_eq!((both.server_id.as_str(), both.server_name.as_str()), ("a", "b"));
    }

    #[test]
    fn normalize_errors_when_both_missing() {
        assert!(normalize_identity(cfg("", "", "http://x")).is_err());
    }

    #[test]
    fn same_connection_ignores_server_id() {
        let a = cfg("id-a", "srv", "http://x");
        let b = cfg("id-b", "srv", "http://x");
        assert!(same_connection_config(&a, &b));

        let c = cfg("id-b", "other", "http://x");
        assert!(!same_connection_config(&a, &c));
    }
}
