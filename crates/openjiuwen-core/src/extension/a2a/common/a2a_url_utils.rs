//! JSON-RPC endpoint URL helpers — mirrors Java `A2aUrlUtils`.

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
pub use crate::extension::a2a::common::a2a_constants::{JSON_RPC_PATH, WELL_KNOWN_AGENT_CARD_PATH};

/// Normalize a URL to end with the JSON-RPC path. Mirrors Java `A2aUrlUtils.normalizeJsonRpcUrl`.
pub fn normalize_json_rpc_url(url: &str) -> String {
    let normalized = url.strip_suffix('/').unwrap_or(url);
    if normalized.ends_with(JSON_RPC_PATH) {
        return normalized.to_string();
    }
    let normalized = normalized
        .strip_suffix(WELL_KNOWN_AGENT_CARD_PATH)
        .unwrap_or(normalized);
    if normalized.ends_with(JSON_RPC_PATH) {
        normalized.to_string()
    } else {
        format!("{normalized}{JSON_RPC_PATH}")
    }
}

/// Strip the `/a2a/jsonrpc` suffix, returning scheme+host+port.
pub fn strip_json_rpc_path(json_rpc_url: &str) -> String {
    let normalized = json_rpc_url.strip_suffix('/').unwrap_or(json_rpc_url);
    normalized
        .strip_suffix(JSON_RPC_PATH)
        .unwrap_or(normalized)
        .to_string()
}

/// Append the `/a2a/jsonrpc` path if missing. Mirrors Java `A2aUrlUtils.appendJsonRpcPath`.
pub fn append_json_rpc_path(base_url: &str) -> String {
    if base_url.ends_with(JSON_RPC_PATH) {
        base_url.to_string()
    } else {
        format!("{base_url}{JSON_RPC_PATH}")
    }
}

/// Resolve the service base URL (scheme+host+port) from a local AgentCard map.
pub fn resolve_service_base_url(card: &Value) -> Result<String, BaseError> {
    let url = resolve_card_url(card)?;
    Ok(strip_json_rpc_path(&url))
}

fn resolve_card_url(card: &Value) -> Result<String, BaseError> {
    if let Some(url) = card.get("url").and_then(|v| v.as_str()) {
        if !url.trim().is_empty() {
            return Ok(normalize_json_rpc_url(url));
        }
    }
    let interfaces = card
        .get("supportedInterfaces")
        .or_else(|| card.get("supported_interfaces"))
        .and_then(|v| v.as_array());
    if let Some(interfaces) = interfaces {
        for iface in interfaces {
            if let Some(url) = iface.get("url").and_then(|v| v.as_str()) {
                if !url.trim().is_empty() {
                    return Ok(normalize_json_rpc_url(url));
                }
            }
        }
    }
    Err(build_error(
        StatusCode::ParamError,
        "A2A agent card must contain a service url",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_json_rpc_url_appends_path() {
        assert_eq!(
            normalize_json_rpc_url("http://h:8080"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/a2a/jsonrpc"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/.well-known/agent-card.json"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/a2a/jsonrpc/"),
            "http://h:8080/a2a/jsonrpc"
        );
    }

    #[test]
    fn strip_json_rpc_path_returns_base() {
        assert_eq!(
            strip_json_rpc_path("http://h:8080/a2a/jsonrpc"),
            "http://h:8080"
        );
        assert_eq!(
            strip_json_rpc_path("http://h:8080/a2a/jsonrpc/"),
            "http://h:8080"
        );
        assert_eq!(strip_json_rpc_path("http://h:8080"), "http://h:8080");
    }

    #[test]
    fn resolve_service_base_url_from_interfaces() {
        let card = json!({
            "supportedInterfaces": [{"url": "http://h:8080/a2a/jsonrpc"}]
        });
        assert_eq!(resolve_service_base_url(&card).unwrap(), "http://h:8080");
        let card2 = json!({"supportedInterfaces": [{"url": "  "}]});
        assert!(resolve_service_base_url(&card2).is_err());
        let card3 = json!({});
        assert!(resolve_service_base_url(&card3).is_err());
    }
}
