//! SdkTransportSupport - shared HTTP transport helpers for SDK-backed MCP
//! clients (streamable_http / sse).
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.SdkTransportSupport`.
//! File name mirrors Java `SdkTransportSupport.java` (snake_case).

use std::collections::HashMap;

/// Official-SDK transport type for SSE.
pub const CLIENT_TYPE_SSE: &str = "sse";

/// Official-SDK transport type for Streamable HTTP.
pub const CLIENT_TYPE_STREAMABLE_HTTP: &str = "streamable_http";

const CLIENT_TYPE_HTTP: &str = "http";
const CLIENT_TYPE_STREAMABLE_HTTP_HYPHENATED: &str = "streamable-http";

pub use super::parsed_mcp_http_target::ParsedMcpHttpTarget as ParsedHttpTransportTarget;

/// Normalize a configured `clientType` the way Java
/// `SdkTransportSupport.normalizeClientType` does: `http`,
/// `streamable-http` and `streamable_http` all become `streamable_http`;
/// a missing/blank value defaults to `sse`.
pub fn normalize_client_type(client_type: Option<&str>) -> String {
    let Some(client_type) = client_type else {
        return CLIENT_TYPE_SSE.to_string();
    };
    let trimmed = client_type.trim();
    if trimmed.is_empty() {
        return CLIENT_TYPE_SSE.to_string();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        CLIENT_TYPE_HTTP | CLIENT_TYPE_STREAMABLE_HTTP_HYPHENATED | CLIENT_TYPE_STREAMABLE_HTTP => {
            CLIENT_TYPE_STREAMABLE_HTTP.to_string()
        }
        other => other.to_string(),
    }
}

/// Split an MCP server URL into the transport `baseUri` and the `endpoint`.
///
/// Mirrors Java `parseHttpTarget`:
/// - no path / root path -> base URI with `/`, endpoint `.`;
/// - `/a/b` -> base URI `/a/`, endpoint `b`;
/// - endpoint is blank -> `.`;
/// - the URL's raw query is carried on the endpoint.
pub fn parse_http_target(server_path: &str) -> Result<ParsedHttpTransportTarget, String> {
    let server_uri =
        url::Url::parse(server_path).map_err(|e| format!("Invalid MCP server URI ({e})"))?;
    if !matches!(server_uri.scheme(), "http" | "https")
        || !server_uri.username().is_empty()
        || server_uri.password().is_some()
    {
        return Err("MCP requires an HTTP(S) server URL without user information".into());
    }
    let raw_path = server_uri.path();
    let raw_query = server_uri.query();

    if raw_path.is_empty() || raw_path == "/" {
        return Ok(ParsedHttpTransportTarget {
            base_uri: build_base_uri(&server_uri, "/")?,
            endpoint: build_endpoint_uri(".", raw_query),
        });
    }

    let last_slash = raw_path.rfind('/');
    let base_path = match last_slash {
        Some(index) => &raw_path[..=index],
        None => "/",
    };
    let endpoint = match last_slash {
        Some(index) => {
            let name = &raw_path[index + 1..];
            if name.is_empty() {
                "."
            } else {
                name
            }
        }
        None => raw_path,
    };

    Ok(ParsedHttpTransportTarget {
        base_uri: build_base_uri(&server_uri, base_path)?,
        endpoint: build_endpoint_uri(endpoint, raw_query),
    })
}

/// Append auth query params to an endpoint, percent-encoding each key/value.
/// Mirrors Java `withAuthQuery`.
pub fn with_auth_query(endpoint: &str, auth_query_params: &HashMap<String, String>) -> String {
    if auth_query_params.is_empty() {
        return endpoint.to_string();
    }
    let pairs: Vec<String> = auth_query_params
        .iter()
        .map(|(k, v)| {
            format!(
                "{}={}",
                urlencoding::encode(k.as_str()),
                urlencoding::encode(v.as_str())
            )
        })
        .collect();
    let joiner = pairs.join("&");
    format!(
        "{}{}{}",
        endpoint,
        if endpoint.contains('?') { "&" } else { "?" },
        joiner
    )
}

fn build_base_uri(server_uri: &url::Url, path: &str) -> Result<String, String> {
    let origin = server_uri.origin().ascii_serialization();
    let base_path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    url::Url::parse(&format!("{origin}{base_path}"))
        .map(|u| u.to_string())
        .map_err(|e| format!("Invalid MCP server URI ({e})"))
}

fn build_endpoint_uri(path: &str, query: Option<&str>) -> String {
    match query {
        Some(query) if !query.is_empty() => format!("{path}?{query}"),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_client_type_matches_java() {
        assert_eq!(normalize_client_type(None), "sse");
        assert_eq!(normalize_client_type(Some("")), "sse");
        assert_eq!(normalize_client_type(Some("sse")), "sse");
        assert_eq!(normalize_client_type(Some("http")), "streamable_http");
        assert_eq!(
            normalize_client_type(Some("streamable-http")),
            "streamable_http"
        );
        assert_eq!(
            normalize_client_type(Some("streamable_http")),
            "streamable_http"
        );
        assert_eq!(normalize_client_type(Some("HTTP")), "streamable_http");
        assert_eq!(normalize_client_type(Some("custom")), "custom");
    }

    #[test]
    fn parse_http_target_splits_base_and_endpoint() {
        let target = parse_http_target("http://host:8080/a/b").unwrap();
        assert_eq!(target.base_uri, "http://host:8080/a/");
        assert_eq!(target.endpoint, "b");
    }

    #[test]
    fn parse_http_target_root_uses_dot_endpoint() {
        let target = parse_http_target("http://host:8080/").unwrap();
        assert_eq!(target.base_uri, "http://host:8080/");
        assert_eq!(target.endpoint, ".");

        let target = parse_http_target("http://host:8080").unwrap();
        assert_eq!(target.base_uri, "http://host:8080/");
        assert_eq!(target.endpoint, ".");
    }

    #[test]
    fn parse_http_target_keeps_query_on_endpoint() {
        let target = parse_http_target("http://host/mcp?x=1").unwrap();
        assert_eq!(target.base_uri, "http://host/");
        assert_eq!(target.endpoint, "mcp?x=1");
    }

    #[test]
    fn with_auth_query_appends_or_joins() {
        let empty = HashMap::new();
        assert_eq!(with_auth_query("http://h/mcp", &empty), "http://h/mcp");

        let params = HashMap::from([("token".to_string(), "a b".to_string())]);
        assert_eq!(
            with_auth_query("http://h/mcp", &params),
            "http://h/mcp?token=a%20b"
        );
        assert_eq!(
            with_auth_query("http://h/mcp?existing=1", &params),
            "http://h/mcp?existing=1&token=a%20b"
        );
    }
}
