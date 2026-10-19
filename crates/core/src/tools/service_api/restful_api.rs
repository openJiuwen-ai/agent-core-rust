//! RESTful API tool — mirrors Java
//! `com.openjiuwen.core.foundation.tool.service_api.RestfulApi`.
//!
//! Executes HTTP requests via `reqwest` (instead of JDK `HttpClient`). Mirrors
//! the Java pipeline: `validateCard` → `invoke` (schema-validate inputs,
//! `ApiParamMapper.map`) → `executeRequest` (`resolveUrl` →
//! `buildHttpRequest` → `buildHttpClient` with proxy + SSL) →
//! `validateResponse` (size + status) → `formatResponse` (via `ParserRegistry`).
//! Streaming is unsupported (mirrors Java `stream()` throwing).

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::security::{configure_http_client_ssl, get_ssl_config};
use crate::common::url_utils::{check_url_is_valid, get_global_proxy_url};
use crate::common::utils::format_with_schema;
use crate::tools::service_api::api_param::{ApiParamLocation, ApiParamMapper};
use crate::tools::service_api::parser::ParserRegistry;
use crate::tools::service_api::restful_api_card::{RestfulApiCard, SUPPORTED_METHODS};
use crate::tools::tool_card::Tool;

/// RESTful API tool. Mirrors Java `RestfulApi extends Tool`.
#[derive(Debug)]
pub struct RestfulApi {
    card: RestfulApiCard,
    url: String,
    method: String,
    timeout: f64,
    max_response_byte_size: usize,
    api_param_mapper: ApiParamMapper,
}

impl RestfulApi {
    /// Construct from a [`RestfulApiCard`]. Mirrors Java
    /// `RestfulApi(RestfulApiCard)`: validates the card, upper-cases the
    /// method, builds the param mapper.
    pub fn new(card: RestfulApiCard) -> Result<Self, BaseError> {
        Self::validate_card(&card)?;
        let url = card.url.clone();
        let method = card.method.to_uppercase();
        let timeout = card.timeout;
        let max_response_byte_size = card.max_response_byte_size;
        let api_param_mapper = ApiParamMapper::new(
            card.card.input_params.clone(),
            card.queries.clone(),
            card.headers.clone(),
            card.paths.clone(),
        );
        Ok(Self {
            card,
            url,
            method,
            timeout,
            max_response_byte_size,
            api_param_mapper,
        })
    }

    /// Validate URL and method. Mirrors Java `validateCard`.
    fn validate_card(card: &RestfulApiCard) -> Result<(), BaseError> {
        let method_upper = card.method.to_uppercase();
        if !SUPPORTED_METHODS.contains(&method_upper.as_str()) {
            return Err(build_error(
                StatusCode::ToolRestfulApiCardConfigInvalid,
                format!(
                    "unsupported method: {}, only accepts: {:?}",
                    card.method, SUPPORTED_METHODS
                ),
            ));
        }
        // Python parity: empty URL accepted at construction, fails at invoke.
        if card.url.trim().is_empty() {
            return Ok(());
        }
        check_url_is_valid(&card.url).map_err(|_| {
            build_error(
                StatusCode::ToolRestfulApiCardConfigInvalid,
                format!("invalid url: {}", card.url),
            )
        })
    }

    /// Build the HTTP client with proxy + SSL config. Mirrors Java
    /// `buildHttpClient` + `configureProxy` + `configureSsl`.
    fn build_http_client(
        &self,
        resolved_url: &str,
        timeout_sec: f64,
    ) -> Result<reqwest::Client, BaseError> {
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_millis((timeout_sec * 1000.0) as u64));

        // Proxy (mirrors Java configureProxy via UrlUtils.getGlobalProxyUrl).
        if let Some(proxy_url) = get_global_proxy_url(resolved_url) {
            if !proxy_url.trim().is_empty() {
                if let Ok(parsed) = url::Url::parse(&proxy_url) {
                    if let (Some(host), Some(port)) = (parsed.host_str(), parsed.port()) {
                        let proxy_addr = format!("{}:{}", host, port);
                        let proxy = reqwest::Proxy::all(&proxy_addr).map_err(|e| {
                            build_error(
                                StatusCode::ToolRestfulApiExecutionError,
                                format!("invalid proxy '{}': {}", proxy_addr, e),
                            )
                        })?;
                        builder = builder.proxy(proxy);
                    }
                }
            }
        }

        // SSL (mirrors Java configureSsl via SslUtils.getSslConfig).
        let ssl_cfg = get_ssl_config(
            "RESTFUL_SSL_VERIFY",
            "RESTFUL_SSL_CERT",
            &["false", "0", "off"],
            resolved_url.starts_with("https://"),
        );
        // Java: RESTFUL_SSL_VERIFY explicitly truthy but no cert → error.
        if ssl_cfg.ssl_verify && ssl_cfg.explicitly_enabled && ssl_cfg.ssl_cert_path.is_none() {
            return Err(build_error(
                StatusCode::CommonSslCertInvalid,
                "when RESTFUL_SSL_VERIFY=true, must provide ssl cert",
            ));
        }
        builder = configure_http_client_ssl(
            builder,
            resolved_url,
            ssl_cfg.ssl_verify,
            ssl_cfg.ssl_cert_path.as_deref(),
        );

        builder.build().map_err(|e| {
            build_error(
                StatusCode::ToolRestfulApiExecutionError,
                format!("build http client failed: {}", e),
            )
        })
    }

    /// Resolve path placeholders + append query params. Mirrors Java
    /// `resolveUrl`.
    fn resolve_url(&self, map_results: &HashMap<ApiParamLocation, Value>) -> String {
        let mut resolved = self.url.clone();
        if let Some(path_params) = map_results
            .get(&ApiParamLocation::Path)
            .and_then(|v| v.as_object())
        {
            for (k, v) in path_params {
                let val = if let Some(s) = v.as_str() {
                    s.to_string()
                } else {
                    v.to_string()
                };
                resolved = resolved.replace(&format!("{{{}}}", k), &val);
            }
        }
        let query_params = map_results
            .get(&ApiParamLocation::Query)
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        append_query_params(&resolved, &query_params)
    }

    /// Build + send the HTTP request. Mirrors Java `executeRequest` +
    /// `buildHttpRequest` + `configureMethodAndBody`. Returns the raw
    /// `(status, headers, body_bytes)`.
    async fn execute_request(
        &self,
        map_results: &HashMap<ApiParamLocation, Value>,
        timeout_sec: f64,
    ) -> Result<(u16, HashMap<String, String>, Vec<u8>), BaseError> {
        let resolved_url = self.resolve_url(map_results);
        let client = self.build_http_client(&resolved_url, timeout_sec)?;
        let method = reqwest::Method::from_bytes(self.method.as_bytes()).map_err(|e| {
            build_error(
                StatusCode::ToolRestfulApiCardConfigInvalid,
                format!("invalid method '{}': {}", self.method, e),
            )
        })?;
        let mut req = client
            .request(method, &resolved_url)
            .timeout(Duration::from_millis((timeout_sec * 1000.0) as u64));

        // Headers (mirrors Java: HEADER params).
        if let Some(headers) = map_results
            .get(&ApiParamLocation::Header)
            .and_then(|v| v.as_object())
        {
            for (k, v) in headers {
                let val = if let Some(s) = v.as_str() {
                    s.to_string()
                } else {
                    v.to_string()
                };
                req = req.header(k, val);
            }
        }

        let body_params = map_results
            .get(&ApiParamLocation::Body)
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();

        let is_bodyless = matches!(self.method.as_str(), "GET" | "HEAD" | "OPTIONS");
        if is_bodyless {
            // GET/HEAD/OPTIONS: append body params as query.
            let mut url_with_q = resolved_url.clone();
            if !body_params.is_empty() {
                url_with_q = append_query_params(&url_with_q, &body_params);
                req = self
                    .build_http_client(&resolved_url, timeout_sec)?
                    .request(
                        reqwest::Method::from_bytes(self.method.as_bytes()).unwrap(),
                        &url_with_q,
                    )
                    .timeout(Duration::from_millis((timeout_sec * 1000.0) as u64));
                // re-apply headers (new request).
                if let Some(headers) = map_results
                    .get(&ApiParamLocation::Header)
                    .and_then(|v| v.as_object())
                {
                    for (k, v) in headers {
                        let val = if let Some(s) = v.as_str() {
                            s.to_string()
                        } else {
                            v.to_string()
                        };
                        req = req.header(k, val);
                    }
                }
            }
        } else if self.method == "DELETE" {
            if !body_params.is_empty() {
                req = req
                    .header("Content-Type", "application/json")
                    .json(&Value::Object(body_params));
            }
            // DELETE with empty body: no body publisher (java noBody).
        } else {
            // POST / PUT / PATCH: JSON body.
            req = req
                .header("Content-Type", "application/json")
                .json(&Value::Object(body_params));
        }

        let resp = req.send().await.map_err(|e| {
            if e.is_timeout() {
                build_error(
                    StatusCode::ToolRestfulApiExecutionTimeout,
                    format!(
                        "method=invoke, timeout={}, card.url={}",
                        timeout_sec, self.url
                    ),
                )
            } else {
                build_error(
                    StatusCode::ToolRestfulApiExecutionError,
                    format!("method=invoke, reason={}, card.url={}", e, self.url),
                )
            }
        })?;

        let status = resp.status().as_u16();
        let mut headers = HashMap::new();
        for (k, v) in resp.headers().iter() {
            if let Ok(s) = v.to_str() {
                headers.insert(k.as_str().to_string(), s.to_string());
            }
        }
        let body = resp.bytes().await.map_err(|e| {
            build_error(
                StatusCode::ToolRestfulApiExecutionError,
                format!("read body failed: {}", e),
            )
        })?;
        Ok((status, headers, body.to_vec()))
    }

    /// Validate response size + status. Mirrors Java `validateResponse`.
    fn validate_response(
        &self,
        status: u16,
        body: &[u8],
        max_response_byte_size: usize,
        raise_for_status: bool,
    ) -> Result<(), BaseError> {
        if body.len() > max_response_byte_size {
            return Err(build_error(
                StatusCode::ToolRestfulApiResponseSizeExceedLimit,
                format!(
                    "method=invoke, max_length={}, actual_length={}, card.url={}",
                    max_response_byte_size,
                    body.len(),
                    self.url
                ),
            ));
        }
        if raise_for_status && (status < 200 || status >= 400) {
            let reason = reason_phrase(status);
            return Err(build_error(
                StatusCode::ToolRestfulApiResponseError,
                format!(
                    "method=invoke, code={}, reason={}, card.url={}",
                    status, reason, self.url
                ),
            ));
        }
        Ok(())
    }

    /// Format the response via `ParserRegistry`. Mirrors Java `formatResponse`.
    fn format_response(
        &self,
        status: u16,
        headers: &HashMap<String, String>,
        body: &[u8],
    ) -> Result<Value, BaseError> {
        let parsed = ParserRegistry::instance()
            .parse(headers, body, status as i32)
            .map_err(|e| {
                build_error(
                    StatusCode::ToolRestfulApiResponseProcessError,
                    format!("reason={}, card.url={}", e, self.url),
                )
            })?;
        let mut result = Map::new();
        result.insert("code".to_string(), Value::Number(status.into()));
        result.insert("data".to_string(), parsed);
        result.insert("url".to_string(), Value::String(self.url.clone()));
        let header_val =
            serde_json::to_value(headers).unwrap_or_else(|_| Value::Object(Map::new()));
        result.insert("headers".to_string(), header_val);
        let reason = reason_phrase(status);
        result.insert("reason".to_string(), Value::String(reason.to_string()));
        if (200..300).contains(&status) {
            result.insert("message".to_string(), Value::String("success".to_string()));
        } else {
            result.insert("message".to_string(), Value::String(reason.to_string()));
        }
        Ok(Value::Object(result))
    }
}

#[async_trait]
impl Tool for RestfulApi {
    fn card(&self) -> &crate::tools::tool_card::ToolCard {
        &self.card.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        // Empty URL fails at invoke (Python parity).
        if self.url.is_empty() {
            return Err(build_error(
                StatusCode::ToolRestfulApiExecutionError,
                format!("method=invoke, reason=empty url, card.url={}", self.url),
            ));
        }
        // Schema validation: format inputs against inputParams if defined.
        let mut validated_inputs = inputs.clone();
        let input_params = &self.card.card.input_params;
        if !input_params.is_null() && input_params.is_object() {
            // Keep input as-is if format_with_schema errors (mirrors java
            // fall-through when skip_validate is set). Use the same contract
            // as the rest of the crate.
            if let Ok(formatted) = format_with_schema(&inputs, input_params) {
                validated_inputs = formatted;
            }
        }
        let map_results = self
            .api_param_mapper
            .map(&validated_inputs, ApiParamLocation::Body);
        let timeout_sec = self.timeout;
        let max_size = self.max_response_byte_size;
        let (status, headers, body) = self.execute_request(&map_results, timeout_sec).await?;
        self.validate_response(status, &body, max_size, true)?;
        self.format_response(status, &headers, &body)
    }

    async fn invoke_as_stream_inner(&self, _inputs: Value) -> Vec<Result<Value, BaseError>> {
        vec![Err(build_error(
            StatusCode::ToolStreamNotSupported,
            format!("card.url={}", self.url),
        ))]
    }

    /// `isinstance(self, RestfulApi)` — see `Tool::is_restful_api`. (C36.1)
    fn is_restful_api(&self) -> bool {
        true
    }
}

/// Append query params to a URL. Mirrors Java `appendQueryParams`. Array
/// values repeat the key (`status=available&status=pending`).
fn append_query_params(url: &str, query_params: &Map<String, Value>) -> String {
    if query_params.is_empty() {
        return url.to_string();
    }
    let mut pairs: Vec<String> = Vec::new();
    for (k, v) in query_params {
        let encoded_key = urlencoding::encode(k);
        if let Some(arr) = v.as_array() {
            for item in arr {
                let s = if let Some(x) = item.as_str() {
                    x.to_string()
                } else {
                    item.to_string()
                };
                pairs.push(format!("{}={}", encoded_key, urlencoding::encode(&s)));
            }
        } else {
            let s = if let Some(x) = v.as_str() {
                x.to_string()
            } else {
                v.to_string()
            };
            pairs.push(format!("{}={}", encoded_key, urlencoding::encode(&s)));
        }
    }
    let joiner = pairs.join("&");
    format!(
        "{}{}{}",
        url,
        if url.contains('?') { "&" } else { "?" },
        joiner
    )
}

/// HTTP reason phrase. Mirrors Java `reasonPhrase`.
fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "HTTP Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_query_params_empty_returns_url_unchanged() {
        let m = Map::new();
        assert_eq!(append_query_params("http://x/a", &m), "http://x/a");
    }

    #[test]
    fn append_query_params_single_param() {
        let mut m = Map::new();
        m.insert("k".into(), Value::String("v".into()));
        let url = append_query_params("http://x/a", &m);
        assert_eq!(url, "http://x/a?k=v");
    }

    #[test]
    fn append_query_params_appends_with_ampersand_when_existing_query() {
        let mut m = Map::new();
        m.insert("k".into(), Value::String("v".into()));
        let url = append_query_params("http://x/a?existing=1", &m);
        assert!(url.contains("&k=v"));
    }

    #[test]
    fn append_query_params_array_repeats_key() {
        let mut m = Map::new();
        m.insert(
            "status".into(),
            Value::Array(vec![
                Value::String("available".into()),
                Value::String("pending".into()),
            ]),
        );
        let url = append_query_params("http://x/a", &m);
        assert!(url.contains("status=available"), "{}", url);
        assert!(url.contains("status=pending"), "{}", url);
    }

    #[test]
    fn append_query_params_encodes_spaces() {
        let mut m = Map::new();
        m.insert("q".into(), Value::String("hello world".into()));
        let url = append_query_params("http://x/a", &m);
        assert!(url.contains("q=hello%20world"), "{}", url);
    }

    #[test]
    fn reason_phrase_known_codes() {
        assert_eq!(reason_phrase(200), "OK");
        assert_eq!(reason_phrase(404), "Not Found");
        assert_eq!(reason_phrase(500), "Internal Server Error");
    }

    #[test]
    fn reason_phrase_unknown_code_returns_placeholder() {
        assert_eq!(reason_phrase(599), "HTTP Unknown");
    }

    fn card(url: &str, method: &str) -> RestfulApiCard {
        RestfulApiCard::builder()
            .url(url)
            .method(method)
            .name("t")
            .build()
    }

    #[test]
    fn validate_card_rejects_unsupported_method() {
        let c = card("/users", "BOGUS");
        let r = RestfulApi::new(c);
        assert!(r.is_err());
        let err = r.unwrap_err();
        assert_eq!(err.status(), StatusCode::ToolRestfulApiCardConfigInvalid);
    }

    #[test]
    fn validate_card_accepts_supported_method() {
        // Valid method + http URL (no SSRF reject on http://example.com).
        let c = card("http://example.com/api", "PUT");
        let r = RestfulApi::new(c);
        assert!(r.is_ok(), "{:?}", r.err());
    }

    #[test]
    fn validate_card_accepts_empty_url_for_lazy_invoke_check() {
        let c = card("", "POST");
        let r = RestfulApi::new(c);
        assert!(r.is_ok());
    }

    #[test]
    fn validate_card_rejects_inner_ip_url() {
        // SSRF: loopback IP must be rejected by check_url_is_valid.
        let c = card("http://127.0.0.1:8080/admin", "GET");
        let r = RestfulApi::new(c);
        assert!(r.is_err());
    }

    #[test]
    fn resolve_url_substitutes_path_params_and_appends_queries() {
        let c = RestfulApiCard::builder()
            .url("http://example.com/users/{id}/posts")
            .method("GET")
            .build();
        let api = RestfulApi::new(c).unwrap();
        let mut map = HashMap::new();
        let mut path = Map::new();
        path.insert("id".into(), Value::Number(42.into()));
        map.insert(ApiParamLocation::Path, Value::Object(path));
        let mut query = Map::new();
        query.insert("verbose".into(), Value::Bool(true));
        map.insert(ApiParamLocation::Query, Value::Object(query));
        let url = api.resolve_url(&map);
        assert!(
            url.starts_with("http://example.com/users/42/posts"),
            "{}",
            url
        );
        assert!(url.contains("verbose=true"), "{}", url);
    }

    #[tokio::test]
    async fn invoke_rejects_empty_url() {
        let c = card("", "POST");
        let api = RestfulApi::new(c).unwrap();
        let r = api.invoke(Value::Object(Map::new())).await;
        assert!(r.is_err());
        assert_eq!(
            r.unwrap_err().status(),
            StatusCode::ToolRestfulApiExecutionError
        );
    }

    #[tokio::test]
    async fn invoke_as_stream_unsupported() {
        let c = card("http://example.com/a", "POST");
        let api = RestfulApi::new(c).unwrap();
        let r = api.invoke_as_stream(Value::Null).await;
        assert_eq!(r.len(), 1);
        assert!(r[0].is_err());
        assert_eq!(
            r[0].as_ref().unwrap_err().status(),
            StatusCode::ToolStreamNotSupported
        );
    }

    /// `isinstance(self, RestfulApi)` — the result-dialect probe
    /// `tool_comp.py:92` reads (C36.1).
    #[test]
    fn is_restful_api_probe() {
        let api = RestfulApi::new(card("http://example.com/a", "POST")).unwrap();
        assert!(api.is_restful_api());
    }
}
