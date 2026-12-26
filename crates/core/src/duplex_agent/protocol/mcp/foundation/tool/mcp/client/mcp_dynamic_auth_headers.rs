//! Transport creation and version probes use identical validation.
//! Never include a header value in diagnostics.
use crate::common::exception::{build_error, BaseError, StatusCode};
use reqwest::header::{HeaderName, HeaderValue};
use std::collections::HashMap;

use super::mcp_auth_headers_provider::McpAuthHeadersProvider;
use crate::tools::McpServerConfig;
use std::sync::{Arc, RwLock};

type Provider = Arc<dyn McpAuthHeadersProvider + Send + Sync>;
static PROVIDER: RwLock<Option<Provider>> = RwLock::new(None);

/// Process-wide host callback. Only transports receive resolved credentials.
pub struct McpDynamicAuthHeaders;
impl McpDynamicAuthHeaders {
    /// 替换进程内的认证头提供方。已建立的连接继续使用握手时的请求头。
    pub fn register(provider: Option<Provider>) {
        let previous = std::mem::replace(&mut *PROVIDER.write().unwrap(), provider);
        drop(previous);
    }
    /// 清除提供方，后续建连只使用配置中给出的认证头。
    pub fn clear() {
        Self::register(None)
    }
    /// 获取提供方快照，允许在回调中重新注册。
    pub fn current() -> Option<Provider> {
        PROVIDER.read().unwrap().clone()
    }
    /// 在配置副本上按名称忽略大小写合并请求头。提供方不可用时沿用原配置。
    ///
    /// # Errors
    /// 提供方返回的请求头名称或值不符合 HTTP 格式时返回配置错误。
    pub fn apply(config: &McpServerConfig) -> Result<McpServerConfig, BaseError> {
        let Some(provider) = Self::current() else {
            return Ok(config.clone());
        };
        // Never hold the registry lock during a callback. A host may rotate the
        // provider in its own callback. Invalid headers still fail validation.
        let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            config.with_dynamic_headers(provider.as_ref())
        }));
        resolved.unwrap_or_else(|_| Ok(config.clone()))
    }
}

pub(crate) fn parse(
    source: &HashMap<String, String>,
) -> Result<HashMap<HeaderName, HeaderValue>, BaseError> {
    let mut headers = HashMap::new();
    for (key, value) in source {
        let name = HeaderName::from_bytes(key.as_bytes()).map_err(|e| {
            build_error(
                StatusCode::ConfigError,
                format!("Invalid MCP auth header name '{}': {e}", key),
            )
        })?;
        let value = HeaderValue::from_str(value).map_err(|e| {
            build_error(
                StatusCode::ConfigError,
                format!("Invalid MCP auth header value for '{key}': {e}"),
            )
        })?;
        let mut value = value;
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_values_stay_out_of_errors_and_debug() {
        let mut values = HashMap::from([("X-Trace".to_owned(), "private-token".to_owned())]);
        let parsed = parse(&values).unwrap();
        assert!(!format!("{parsed:?}").contains("private-token"));
        values.insert("X-Trace".into(), "private-token\nmore".into());
        assert!(!parse(&values)
            .unwrap_err()
            .message()
            .contains("private-token"));
    }
}
#[test]
fn transport_callback_does_not_lock_or_mutate_the_template() {
    let c:McpServerConfig=serde_json::from_value(serde_json::json!({
        "server_id":"rotating-test","server_name":"demo","server_path":"url","auth_headers":{"Authorization":"base","other":"keep"}
    })).unwrap();
    McpDynamicAuthHeaders::register(Some(Arc::new(|id: &str, _: &str| {
        if id != "rotating-test" {
            return None;
        }
        McpDynamicAuthHeaders::clear();
        Some(HashMap::from([(
            "authorization".to_owned(),
            "rotated".to_owned(),
        )]))
    })));
    let next = McpDynamicAuthHeaders::apply(&c).unwrap();
    assert_eq!(next.auth_headers.len(), 2);
    assert_eq!(next.auth_headers["authorization"], "rotated");
    assert_eq!(
        McpDynamicAuthHeaders::apply(&c).unwrap().auth_headers["Authorization"],
        "base"
    );
    McpDynamicAuthHeaders::register(Some(Arc::new(|id: &str, _: &str| {
        if id == "rotating-test" {
            panic!("host unavailable")
        }
        None::<HashMap<String, String>>
    })));
    let fallback = McpDynamicAuthHeaders::apply(&c);
    McpDynamicAuthHeaders::clear();
    assert_eq!(fallback.unwrap().auth_headers, c.auth_headers);
}
