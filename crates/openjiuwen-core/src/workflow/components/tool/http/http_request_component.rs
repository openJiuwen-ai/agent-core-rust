//! `tool/http/http_request_component.py` — `HTTPRequestComponent`.
//!
//! A workflow node that performs one HTTP request per invocation and answers
//! the response in the workflow's `{statusCode, headers, body, url, ok}` shape.
//!
//! # Python → Rust mapping (http_request_component.py)
//!
//! | Python | here |
//! |---|---|
//! | `HttpAuthType` (28-34) | [`HttpAuthType`] |
//! | `HttpContentType` (37-43) | [`HttpContentType`] |
//! | `HttpResponseFormat` (46-51) | [`HttpResponseFormat`] |
//! | `HttpAuthConfig` (54-68) | [`HttpAuthConfig`] |
//! | `HttpRequestBodyConfig` (71-77) | [`HttpRequestBodyConfig`] |
//! | `HttpResponseHandlingConfig` (80-87) | [`HttpResponseHandlingConfig`] |
//! | `HttpAdvancedOptionsConfig` (90-99) | [`HttpAdvancedOptionsConfig`] |
//! | `HttpRetryConfig` (102-107) | [`HttpRetryConfig`] |
//! | `HttpRateLimitConfig` (110-113) | [`HttpRateLimitConfig`] |
//! | `HttpRequestParamConfig` (116-128) | [`HttpRequestParamConfig`] |
//! | `HttpComponentConfig` (131-133) | [`HttpComponentConfig`] |
//! | `TEXT_CONTENT_TYPES` (137-138) | [`TEXT_CONTENT_TYPES`] |
//! | `invoke` (145-153) | [`HTTPRequestExecutable::invoke_impl`] |
//! | `stream` / `collect` / `transform` (155-168) | the three trait methods |
//! | `_resolve_placeholders` (170-176) | [`HTTPRequestExecutable::resolve_placeholders`] |
//! | `_resolve_template_to_dict` (178-188) | [`HTTPRequestExecutable::resolve_template_to_dict`] |
//! | `process_inputs` (190-238) | [`HTTPRequestExecutable::process_inputs`] |
//! | `make_request` (240-354) | [`HTTPRequestExecutable::make_request`] |
//! | `process_response` (356-418) | [`HTTPRequestExecutable::process_response`] |
//! | `apply_authentication` (420-446) | [`HTTPRequestExecutable::apply_authentication`] |
//! | `prepare_request_body` (448-476) | [`HTTPRequestExecutable::prepare_request_body`] |
//! | `calculate_retry_delay` (478-492) | [`HTTPRequestExecutable::calculate_retry_delay`] |
//! | `HTTPRequestComponent` (494-512) | [`HTTPRequestComponent`] |
//! | `Literal["header","query","body"]` (63) | Rust-only [`HttpAuthLocation`] |
//! | `Literal["full","on-success","on-error"]` (84) | Rust-only [`HttpResponseMode`] |
//! | `Literal["fixed","exponential","linear"]` (107) | Rust-only [`HttpBackoffType`] |
//! | `Literal["second","minute","hour"]` (113) | Rust-only [`HttpRateLimitUnit`] |
//! | `SslUtils.*` (272-278) | [`crate::common::security`] |
//! | `UrlUtils.get_proxy_url` (260) | [`crate::common::url_utils::get_proxy_url`] |
//!
//! The four `Literal[…]` field types become enums (the
//! [`AcceptLanguage`](crate::workflow::components::llm::AcceptLanguage)
//! precedent): Python spells them inline, so the names are the port's own.
//!
//! # Divergences (documented)
//!
//! 1. **`aiohttp` → `reqwest`.** `ClientSession` + `TCPConnector` become a
//!    `reqwest::Client` built **per attempt** (upstream builds a fresh
//!    connector inside the retry loop for the same reason — `make_request`
//!    :270-281, and `test_http_component.py`'s retry test counts the
//!    constructions). Everything the configures touches — SSL verification,
//!    the proxy, the total timeout, `allow_redirects=False` — is applied to
//!    that per-attempt builder. `reqwest` also reads the process proxy
//!    environment by default (`system-proxy`); the port calls
//!    `.no_proxy()` when [`get_proxy_url`] answered `None` so the decision
//!    stays upstream's.
//! 2. **The response body is read as a stream in 8KB chunks.** Upstream reads
//!    `response.content.iter_chunked(8192)` and checks
//!    `max_response_byte_size` after each chunk; the port drives
//!    `Response::bytes_stream()` the same way, so the size guard trips at
//!    the same point and reports the same (mid-stream) byte count.
//! 3. **Binary content crosses the node boundary base64-encoded.** Upstream's
//!    `content` is a `bytes` when the content type is not text-like and
//!    survives into the node's output `body` as-is; [`Value`] has no bytes
//!    (and the node output is JSON), so [`ResponseContent::Bytes`] is
//!    base64-encoded on the way out — the `DashScope` audio convention
//!    already used in this crate. Text-like content types are unaffected.
//! 4. **An invalid UTF-8 body fails the attempt.** Upstream decodes text-like
//!    content with `.decode('utf-8')` inside the retry `try`, so a
//!    `UnicodeDecodeError` is caught by `except Exception` and retried / re-raised
//!    as `HTTP request failed: …`; the port does the same
//!    ([`HTTPRequestExecutable::attempt`]). The JSON/TEXT branch of
//!    `process_response` then only sees `Bytes` for a non-text content type
//!    with an explicit format, where upstream's `.decode()` would raise
//!    uncaught; the port decodes lossily instead of inventing an error code.
//! 5. **`multipart_form` carries its boundary in `Content-Type`.** Upstream
//!    builds an `aiohttp.FormData` and then overwrites the header with the
//!    bare string `multipart/form-data` (`prepare_request_body`, :462-466),
//!    which drops the boundary the body needs. The port builds the multipart
//!    body itself (reqwest's `multipart` feature is not enabled) and sets
//!    `multipart/form-data; boundary=<generated>`, i.e. the request a server
//!    can actually parse. The field values are stringified the way
//!    `str(value)` would.
//! 6. **`headers` / `body` / `authentication` supplied through the inputs are
//!    parsed into the config structs.** Upstream's `process_inputs` copies
//!    `inputs.get('body', {})` / `inputs.get('authentication', {})` verbatim
//!    into the processed dict, and either then raises `AttributeError` when
//!    `make_request` reads `.content_type` / `.type` off a plain dict
//!    (:248-249, 255, 424); only the *empty* dict survives (it is falsy). The port
//!    parses a non-empty object into [`HttpRequestBodyConfig`] /
//!    [`HttpAuthConfig`] (and an empty one yields the same "no body / no auth"
//!    outcome), which is a strict superset of upstream's behaviour.
//! 7. **`process_inputs` no longer mutates the shared config.** Upstream
//!    assigns `body_config.json_data = …` on the config's own
//!    [`HttpRequestBodyConfig`] (:225-226), so the resolved template leaks into
//!    the next invocation; the port resolves a clone.
//! 8. **`ast.literal_eval` → [`parse_python_literal`].** The `{{key}}`
//!    substitution renders values with Python's `str()` (containers as
//!    `repr`), which the existing C34.3 helper parses back. Upstream's
//!    `isinstance(result, dict)` gate and the `except (ValueError, SyntaxError)`
//!    fallthrough both become "non-object → `{}`".
//! 9. **Header names are lower-cased.** `dict(response.headers)` keeps
//!    `aiohttp`'s original casing; `reqwest`'s `HeaderMap` exposes
//!    lower-cased names. Only the outgoing `headers` map is affected — the
//!    content-type lookup lower-cases anyway.
//! 10. **`max_redirects`, `disable_compression`, `disable_follow_track_redirect`,
//!     `use_stream`, `proxy_header`, `rate_limit_config` and
//!     `advanced_options.timeout` are mirrored but unread.** Nothing in
//!     upstream reads them either (`make_request` uses only `proxy`,
//!     `ignore_ssl_issues` and the request-level `timeout`); the fields stay
//!     because they are part of the exported config surface.
//! 11. **`timeout`'s pydantic bounds are not enforced at construction.**
//!    `Field(default=60.0, ge=1.0, le=300.0)` (:127) has no channel through
//!    serde; [`HttpRequestParamConfig::validate`] answers the same check for
//!    callers that want it. Upstream's `HTTPRequestComponent(config)` never
//!    fails, so neither does [`HTTPRequestComponent::new`].
//! 12. **`reason` comes from the status line's canonical phrase.** Upstream
//!    reads `response.reason` off the socket; `reqwest` does not expose it, so
//!    [`RawResponse::reason`] carries `StatusCode::canonical_reason()`. The
//!    field is not part of the node's output (upstream's `process_response`
//!    drops it too).
//! 13. **`collect` / `transform` collapse the stream input first.** Python
//!    passes the generator straight into `invoke` → `process_inputs`, which
//!    then reaches for `.items()` on it — an `AttributeError`. The port drains
//!    each leaf stream to its last frame ([`collapse_input`]), the
//!    sanitisation `End` already performs (`end_comp.rs`'s `split_skeleton`),
//!    so the streaming abilities do what their docstrings say.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::common::security::{
    create_insecure_ssl_context, create_strict_ssl_context, get_ssl_config,
};
use crate::common::url_utils::get_proxy_url;
use crate::graph::executable::{Executable, GraphStream, InputValue};
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::WorkflowComponentMetadata;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};
use crate::workflow::components::llm::intent_detection_comp::parse_python_literal;
use crate::workflow::components::llm::llm_comp::python_repr;

/// Content types whose body is decoded to text — a class attribute of
/// `HTTPRequestExecutable` (http_request_component.py:137-138), not a module
/// constant.
pub const TEXT_CONTENT_TYPES: [&str; 5] = [
    "text/",
    "application/json",
    "application/xml",
    "application/javascript",
    "application/xhtml+xml",
];

/// `build_error(COMPONENT_TOOL_EXECUTION_ERROR, error_msg=…)` — the only error
/// status this module raises (http_request_component.py:299-303, 348-352).
fn execution_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentToolExecutionError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// Python `str(value)` for a `{{key}}` substitution (:172-174): scalars print bare,
/// containers as `repr` (`{'a': 1}`) — which is exactly what
/// [`parse_python_literal`] reads back.
fn template_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => python_repr(other),
    }
}

// ---- the three string enums (http_request_component.py:28-51) ----

/// Python `HttpAuthType` (:28) — the exported `str` enum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpAuthType {
    #[default]
    None,
    Basic,
    Bearer,
    ApiKey,
    Digest,
    Aws,
}

/// Python `HttpContentType` (:37).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpContentType {
    #[default]
    Json,
    Form,
    MultipartForm,
    Binary,
    Text,
    Auto,
}

/// Python `HttpResponseFormat` (:46).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpResponseFormat {
    #[default]
    Autodetect,
    Json,
    Text,
    Binary,
    Buffer,
}

// ---- the four Literal field types (Rust-only enums, divergence preamble) ----

/// Python `HttpAuthConfig.in_location` (`Literal["header","query","body"]`, :63).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpAuthLocation {
    #[default]
    Header,
    Query,
    Body,
}

/// Python `HttpResponseHandlingConfig.response_mode`
/// (`Literal["full","on-success","on-error"]`, :84).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpResponseMode {
    #[default]
    #[serde(rename = "full")]
    Full,
    #[serde(rename = "on-success")]
    OnSuccess,
    #[serde(rename = "on-error")]
    OnError,
}

/// Python `HttpRetryConfig.backoff_type`
/// (`Literal["fixed","exponential","linear"]`, :107).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpBackoffType {
    Fixed,
    #[default]
    Exponential,
    Linear,
}

/// Python `HttpRateLimitConfig.unit` (`Literal["second","minute","hour"]`, :113).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpRateLimitUnit {
    #[default]
    Second,
    Minute,
    Hour,
}

// ---- HttpAuthConfig (http_request_component.py:54-68) ----

/// Python `HttpAuthConfig` (:54).
///
/// `Default` is hand-written because the field is `#[serde(default = "…")]`:
/// a derive would answer `String::default()` and drop the pydantic `"Authorization"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpAuthConfig {
    /// `type`, default `HttpAuthType.NONE`.
    #[serde(rename = "type", default)]
    pub type_: HttpAuthType,
    /// `username`, default `None` (Basic/Digest).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// `password`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// `token`, default `None` (Bearer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// `api_key`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// `in_location`, default `"header"`.
    #[serde(default)]
    pub in_location: HttpAuthLocation,
    /// `name`, default `"Authorization"`.
    #[serde(default = "default_auth_header_name")]
    pub name: String,
    /// `access_key`, default `None` (AWS Signature).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_key: Option<String>,
    /// `secret_key`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
    /// `region`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

fn default_auth_header_name() -> String {
    "Authorization".to_string()
}

impl Default for HttpAuthConfig {
    fn default() -> Self {
        Self {
            type_: HttpAuthType::None,
            username: None,
            password: None,
            token: None,
            api_key: None,
            in_location: HttpAuthLocation::Header,
            name: default_auth_header_name(),
            access_key: None,
            secret_key: None,
            region: None,
        }
    }
}

// ---- HttpRequestBodyConfig (http_request_component.py:71-77) ----

/// Python `HttpRequestBodyConfig` (:71).
///
/// `json_data: Union[Dict[str, Any], str, None]` becomes `Option<Value>`: a
/// [`Value::String`] is upstream's template branch (`process_inputs`, :225-226).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HttpRequestBodyConfig {
    /// `content_type`, default `HttpContentType.JSON`.
    #[serde(default)]
    pub content_type: HttpContentType,
    /// `json_data`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_data: Option<Value>,
    /// `form_data`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_data: Option<Map<String, Value>>,
    /// `multipart_form`, default `None` (file uploads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multipart_form: Option<Map<String, Value>>,
    /// `binary_data`, default `None` — a base64 string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_data: Option<String>,
    /// `text_data`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_data: Option<String>,
}

// ---- HttpResponseHandlingConfig (http_request_component.py:80-87) ----

/// Python `HttpResponseHandlingConfig` (:80).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpResponseHandlingConfig {
    /// `response_format`, default `AUTODETECT`.
    #[serde(default)]
    pub response_format: HttpResponseFormat,
    /// `response_code_success_codes`, default `[200, 201, 202, 204]`.
    #[serde(default = "default_success_codes")]
    pub response_code_success_codes: Vec<i64>,
    /// `response_code_failure_codes`, default `[]`.
    #[serde(default)]
    pub response_code_failure_codes: Vec<i64>,
    /// `response_mode`, default `"full"`.
    #[serde(default)]
    pub response_mode: HttpResponseMode,
    /// `response_data_property`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_data_property: Option<String>,
    /// `max_redirects`, default `21` (unread upstream — divergence 10).
    #[serde(default = "default_max_redirects")]
    pub max_redirects: i64,
    /// `throw_on_http_error`, default `True` (unread upstream).
    #[serde(default = "default_true")]
    pub throw_on_http_error: bool,
}

impl Default for HttpResponseHandlingConfig {
    fn default() -> Self {
        Self {
            response_format: HttpResponseFormat::Autodetect,
            response_code_success_codes: default_success_codes(),
            response_code_failure_codes: Vec::new(),
            response_mode: HttpResponseMode::Full,
            response_data_property: None,
            max_redirects: default_max_redirects(),
            throw_on_http_error: true,
        }
    }
}

fn default_success_codes() -> Vec<i64> {
    vec![200, 201, 202, 204]
}

fn default_max_redirects() -> i64 {
    21
}

fn default_true() -> bool {
    true
}

// ---- HttpAdvancedOptionsConfig (http_request_component.py:90-99) ----

/// Python `HttpAdvancedOptionsConfig` (:90).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpAdvancedOptionsConfig {
    /// `follow_redirect`, default `True` (unread upstream — divergence 10).
    #[serde(default = "default_true")]
    pub follow_redirect: bool,
    /// `ignore_ssl_issues`, default `False` — the `verify=false` switch.
    #[serde(default)]
    pub ignore_ssl_issues: bool,
    /// `proxy`, default `None` — feeds [`get_proxy_url`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// `timeout`, default `10000` (milliseconds; unread upstream).
    #[serde(default = "default_advanced_timeout")]
    pub timeout: i64,
    /// `disable_compression`, default `False` (unread upstream).
    #[serde(default)]
    pub disable_compression: bool,
    /// `disable_follow_track_redirect`, default `False` (unread upstream).
    #[serde(default)]
    pub disable_follow_track_redirect: bool,
    /// `max_body_length`, default `1048576` (unread upstream).
    #[serde(default = "default_max_body_length")]
    pub max_body_length: i64,
    /// `use_stream`, default `False` (unread upstream).
    #[serde(default)]
    pub use_stream: bool,
    /// `proxy_header`, default `None` (unread upstream).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_header: Option<HashMap<String, String>>,
}

impl Default for HttpAdvancedOptionsConfig {
    fn default() -> Self {
        Self {
            follow_redirect: true,
            ignore_ssl_issues: false,
            proxy: None,
            timeout: default_advanced_timeout(),
            disable_compression: false,
            disable_follow_track_redirect: false,
            max_body_length: default_max_body_length(),
            use_stream: false,
            proxy_header: None,
        }
    }
}

fn default_advanced_timeout() -> i64 {
    10000
}

fn default_max_body_length() -> i64 {
    1048576
}

// ---- HttpRetryConfig (http_request_component.py:113-119) ----

/// Python `HttpRetryConfig` (:113).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpRetryConfig {
    /// `enabled`, default `False`.
    #[serde(default)]
    pub enabled: bool,
    /// `max_retries`, default `3`.
    #[serde(default = "default_max_retries")]
    pub max_retries: i64,
    /// `retry_on_status_codes`, default `[429, 500, 502, 503, 504]`.
    #[serde(default = "default_retry_status_codes")]
    pub retry_on_status_codes: Vec<i64>,
    /// `retry_delay`, default `1000` (milliseconds).
    #[serde(default = "default_retry_delay")]
    pub retry_delay: i64,
    /// `backoff_type`, default `"exponential"`.
    #[serde(default)]
    pub backoff_type: HttpBackoffType,
}

impl Default for HttpRetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_retries: default_max_retries(),
            retry_on_status_codes: default_retry_status_codes(),
            retry_delay: default_retry_delay(),
            backoff_type: HttpBackoffType::Exponential,
        }
    }
}

fn default_max_retries() -> i64 {
    3
}

fn default_retry_status_codes() -> Vec<i64> {
    vec![429, 500, 502, 503, 504]
}

fn default_retry_delay() -> i64 {
    1000
}

// ---- HttpRateLimitConfig (http_request_component.py:110-113) ----

/// Python `HttpRateLimitConfig` (:110) — mirrored, never read (divergence 10).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpRateLimitConfig {
    /// `enabled`, default `False`.
    #[serde(default)]
    pub enabled: bool,
    /// `requests_per_unit`, default `1`.
    #[serde(default = "default_requests_per_unit")]
    pub requests_per_unit: i64,
    /// `unit`, default `"second"`.
    #[serde(default)]
    pub unit: HttpRateLimitUnit,
}

impl Default for HttpRateLimitConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            requests_per_unit: default_requests_per_unit(),
            unit: HttpRateLimitUnit::Second,
        }
    }
}

fn default_requests_per_unit() -> i64 {
    1
}

// ---- HttpRequestParamConfig (http_request_component.py:116-128) ----

/// Python `HttpRequestParamConfig.headers`: `Union[Dict[str, str], str]` (:119)
/// — either a literal header map or a `{{key}}` template that resolves to one
/// (`process_inputs`, :205-212).
///
/// `HashMap` rather than `serde_json::Map`: the latter's methods and trait
/// impls exist only for `String`-keyed `Value` maps, so it cannot carry a
/// `String → String` header map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HttpHeaders {
    /// The template-string form.
    Template(String),
    /// The header-map form.
    Fields(HashMap<String, String>),
}

impl Default for HttpHeaders {
    fn default() -> Self {
        Self::Fields(HashMap::new())
    }
}

/// Python `HttpRequestParamConfig` (:116).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpRequestParamConfig {
    /// `url` — required upstream (`Field(...)`).
    pub url: String,
    /// `method`, default `"GET"`.
    #[serde(default = "default_method")]
    pub method: String,
    /// `headers`, default `{}`.
    #[serde(default)]
    pub headers: HttpHeaders,
    /// `query_parameters`, default `{}`.
    #[serde(default)]
    pub query_parameters: Map<String, Value>,
    /// `body`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<HttpRequestBodyConfig>,
    /// `authentication`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authentication: Option<HttpAuthConfig>,
    /// `response_handling`, default `HttpResponseHandlingConfig()`.
    #[serde(default)]
    pub response_handling: HttpResponseHandlingConfig,
    /// `advanced_options`, default `HttpAdvancedOptionsConfig()`.
    #[serde(default)]
    pub advanced_options: HttpAdvancedOptionsConfig,
    /// `retry_config`, default `HttpRetryConfig()`.
    #[serde(default)]
    pub retry_config: HttpRetryConfig,
    /// `rate_limit_config`, default `HttpRateLimitConfig()`.
    #[serde(default)]
    pub rate_limit_config: HttpRateLimitConfig,
    /// `timeout` in seconds, default `60.0` (`ge=1.0, le=300.0` — divergence 11).
    #[serde(default = "default_request_timeout")]
    pub timeout: f64,
    /// `max_response_byte_size`, default `10 * 1024 * 1024`.
    #[serde(default = "default_max_response_byte_size")]
    pub max_response_byte_size: i64,
}

impl Default for HttpRequestParamConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            method: default_method(),
            headers: HttpHeaders::default(),
            query_parameters: Map::new(),
            body: None,
            authentication: None,
            response_handling: HttpResponseHandlingConfig::default(),
            advanced_options: HttpAdvancedOptionsConfig::default(),
            retry_config: HttpRetryConfig::default(),
            rate_limit_config: HttpRateLimitConfig::default(),
            timeout: default_request_timeout(),
            max_response_byte_size: default_max_response_byte_size(),
        }
    }
}

impl HttpRequestParamConfig {
    /// The pydantic `ge`/`le` pair on `timeout` (:127) — the check
    /// `Field(default=60.0, ge=1.0, le=300.0)` performs at construction, which
    /// serde has no channel for (divergence 11).
    pub fn validate(&self) -> Result<(), BaseError> {
        if !(1.0..=300.0).contains(&self.timeout) {
            return Err(execution_error(&format!(
                "timeout must be between 1.0 and 300.0 seconds, got {}",
                self.timeout
            )));
        }
        Ok(())
    }
}

fn default_method() -> String {
    "GET".to_string()
}

fn default_request_timeout() -> f64 {
    60.0
}

fn default_max_response_byte_size() -> i64 {
    10 * 1024 * 1024
}

// ---- HttpComponentConfig (http_request_component.py:131-133) ----

/// Python `HttpComponentConfig` (:131) — a plain model, not a
/// `ComponentConfig` subclass, so there is no flattened `base` here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HttpComponentConfig {
    /// `request_params`, default `HttpRequestParamConfig()`.
    #[serde(default)]
    pub request_params: HttpRequestParamConfig,
    /// `metadata`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<WorkflowComponentMetadata>,
}

// ---- the processed dict, typed (process_inputs, :190-238) ----

/// The `processed` dict `process_inputs` returns, as a struct. `body` /
/// `authentication` are `Option`s because both arms of upstream's
/// "config object or raw input value" pair land on the same two config types
/// (divergence 6).
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessedParams {
    /// `url`, with `{{key}}` placeholders resolved.
    pub url: String,
    /// `method`, upper-cased.
    pub method: String,
    /// `headers`, config (possibly template-resolved) merged with the inputs'.
    pub headers: HashMap<String, String>,
    /// `query_parameters`, config (placeholders resolved) merged with the inputs'.
    pub query_parameters: Map<String, Value>,
    /// `body`.
    pub body: Option<HttpRequestBodyConfig>,
    /// `authentication`.
    pub authentication: Option<HttpAuthConfig>,
}

/// The raw HTTP response `make_request` builds (:315-321), typed. `content` is
/// text or bytes depending on the response's content type (divergence 3).
#[derive(Clone, Debug, PartialEq)]
pub struct RawResponse {
    /// `status_code`.
    pub status_code: i64,
    /// `headers` — `dict(response.headers)`.
    pub headers: HashMap<String, String>,
    /// `content`.
    pub content: ResponseContent,
    /// `url` — `str(response.url)`.
    pub url: String,
    /// `reason` (divergence 12).
    pub reason: String,
}

/// The `content` half of [`RawResponse`].
#[derive(Clone, Debug, PartialEq)]
pub enum ResponseContent {
    /// A text-like content type, decoded UTF-8.
    Text(String),
    /// Any other content type, kept as bytes.
    Bytes(Vec<u8>),
}

/// The request body [`HTTPRequestExecutable::prepare_request_body`] builds.
#[derive(Clone, Debug, PartialEq)]
pub enum RequestBody {
    /// JSON (`json.dumps`), `text/plain`, or a urlencoded form.
    Text(String),
    /// `application/octet-stream` (base64-decoded) or a multipart payload.
    Bytes(Vec<u8>),
}

// ---- HTTPRequestExecutable (http_request_component.py:136-492) ----

/// Python `HTTPRequestExecutable` (:136).
pub struct HTTPRequestExecutable {
    /// Python `self.config`.
    config: HttpComponentConfig,
    /// Python `self.request_params` (the same object as `config.request_params`
    /// upstream, cloned here because the config is shared).
    request_params: HttpRequestParamConfig,
}

impl HTTPRequestExecutable {
    /// Python `__init__` (:140-143).
    pub fn new(config: HttpComponentConfig) -> Self {
        let request_params = config.request_params.clone();
        Self {
            config,
            request_params,
        }
    }

    /// Python's `self.config` attribute.
    pub fn config(&self) -> &HttpComponentConfig {
        &self.config
    }

    /// Python's `self.request_params` attribute.
    pub fn request_params(&self) -> &HttpRequestParamConfig {
        &self.request_params
    }

    /// Python `invoke` (:145-153) — process, request, respond.
    async fn invoke_impl(&self, inputs: Value) -> Result<Value, BaseError> {
        let processed = self.process_inputs(&inputs);
        let response = self.make_request(&processed).await?;
        Ok(self.process_response(&response))
    }

    /// Python `_resolve_placeholders` (:170-176): `{{key}}` → `str(value)` for
    /// every top-level input key. A non-object `inputs` has no items upstream
    /// (`AttributeError`); the port leaves the template unchanged.
    pub fn resolve_placeholders(template: &str, inputs: &Value) -> String {
        let Some(map) = inputs.as_object() else {
            return template.to_string();
        };
        let mut resolved = template.to_string();
        for (key, value) in map {
            resolved = resolved.replace(&format!("{{{{{key}}}}}"), &template_str(value));
        }
        resolved
    }

    /// Python `_resolve_template_to_dict` (:178-188): resolve, then
    /// `ast.literal_eval`; anything that is not a dict → `{}`.
    pub fn resolve_template_to_dict(template: &str, inputs: &Value) -> Map<String, Value> {
        let resolved = Self::resolve_placeholders(template, inputs);
        match parse_python_literal(&resolved) {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }

    /// Python `process_inputs` (:190-238) — merge the config with the inputs.
    ///
    /// Upstream is `async` with no `await`; the port is sync. It also mutates
    /// the config's body (`:225-226`); the port clones instead (divergence 7).
    pub fn process_inputs(&self, inputs: &Value) -> ProcessedParams {
        let params = &self.request_params;

        let url = Self::resolve_placeholders(&params.url, inputs);

        // `inputs.get('method', self.request_params.method)` — a non-string
        // input would raise upstream; the port falls back to the configured
        // method.
        let method = inputs
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or(&params.method)
            .to_uppercase();

        let mut headers: HashMap<String, String> = match &params.headers {
            HttpHeaders::Template(template) => Self::resolve_template_to_dict(template, inputs)
                .into_iter()
                .map(|(key, value)| (key, header_value_str(&value)))
                .collect(),
            HttpHeaders::Fields(fields) => fields.clone(),
        };
        if let Some(extra) = inputs.get("headers").and_then(Value::as_object) {
            for (key, value) in extra {
                headers.insert(key.clone(), header_value_str(value));
            }
        }

        let mut query_parameters = params.query_parameters.clone();
        for (_, value) in query_parameters.iter_mut() {
            if let Value::String(text) = value {
                *value = Value::String(Self::resolve_placeholders(text, inputs));
            }
        }
        if let Some(extra) = inputs.get("query_parameters").and_then(Value::as_object) {
            for (key, value) in extra {
                query_parameters.insert(key.clone(), value.clone());
            }
        }

        let body = match &params.body {
            Some(body_config) => {
                let mut body_config = body_config.clone();
                if let Some(Value::String(template)) = &body_config.json_data {
                    body_config.json_data = Some(Value::Object(Self::resolve_template_to_dict(
                        template, inputs,
                    )));
                }
                Some(body_config)
            }
            None => inputs.get("body").and_then(parse_body_config),
        };

        let authentication = match &params.authentication {
            Some(auth_config) => Some(auth_config.clone()),
            None => inputs.get("authentication").and_then(parse_auth_config),
        };

        ProcessedParams {
            url,
            method,
            headers,
            query_parameters,
            body,
            authentication,
        }
    }

    /// Python `make_request` (:240-354) — authentication, body, proxy, then the
    /// retry loop around one request attempt.
    pub async fn make_request(&self, params: &ProcessedParams) -> Result<RawResponse, BaseError> {
        let mut headers = params.headers.clone();
        self.apply_authentication(&mut headers, params.authentication.as_ref());

        let (request_body, content_type) = self.prepare_request_body(params.body.as_ref())?;
        if let Some(content_type) = content_type {
            headers.insert("Content-Type".to_string(), content_type);
        }

        let proxy = get_proxy_url(
            &params.url,
            self.request_params.advanced_options.proxy.as_deref(),
        );
        let timeout_seconds = self.request_params.timeout;
        let retry = &self.request_params.retry_config;
        let max_retries = if retry.enabled { retry.max_retries } else { 0 };
        let mut retry_count = 0i64;

        while retry_count <= max_retries {
            match self
                .attempt(
                    &params.url,
                    &params.method,
                    &headers,
                    &params.query_parameters,
                    request_body.as_ref(),
                    proxy.as_deref(),
                    timeout_seconds,
                )
                .await
            {
                Ok(response) => {
                    let retryable = retry.enabled
                        && retry.retry_on_status_codes.contains(&response.status_code)
                        && retry_count < max_retries;
                    if retryable {
                        tokio::time::sleep(self.retry_delay(retry_count)).await;
                        retry_count += 1;
                        continue;
                    }
                    return Ok(response);
                }
                Err(error) => {
                    if retry.enabled && retry_count < max_retries {
                        tokio::time::sleep(self.retry_delay(retry_count)).await;
                        retry_count += 1;
                        continue;
                    }
                    // `except Exception` re-raised: `str(e)` is the inner
                    // error's rendered message.
                    return Err(execution_error(&format!(
                        "HTTP request failed: {}",
                        error.message()
                    )));
                }
            }
        }

        // Unreachable: the loop returns or advances until `retry_count` passes
        // `max_retries`, at which point the branch above returns.
        Err(execution_error(&format!(
            "HTTP request failed: retry loop exhausted for {}",
            params.url
        )))
    }

    /// One request attempt with its own client — upstream's
    /// `ClientSession(connector=…)` inside the loop (:270-281).
    #[allow(clippy::too_many_arguments)]
    async fn attempt(
        &self,
        url: &str,
        method: &str,
        headers: &HashMap<String, String>,
        query_parameters: &Map<String, Value>,
        request_body: Option<&RequestBody>,
        proxy: Option<&str>,
        timeout_seconds: f64,
    ) -> Result<RawResponse, BaseError> {
        let url_is_https = url.to_lowercase().starts_with("https://");
        // `SslUtils.get_ssl_config("HTTP_SSL_VERIFY", "HTTP_SSL_CERT", ["false"], url_is_https)`
        // (:273).
        let ssl = get_ssl_config("HTTP_SSL_VERIFY", "HTTP_SSL_CERT", &["false"], url_is_https);
        let mut builder =
            if ssl.ssl_verify && !self.request_params.advanced_options.ignore_ssl_issues {
                create_strict_ssl_context(ssl.ssl_cert_path.as_deref())?
            } else {
                create_insecure_ssl_context()?
            };

        // `allow_redirects=False` + `ClientTimeout(total=…)` (:288-289); the
        // redirect policy is `reqwest`'s analogue of the `aiohttp` flag.
        builder = builder
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs_f64(timeout_seconds));
        builder = match proxy {
            Some(proxy) if !proxy.trim().is_empty() => {
                builder.proxy(reqwest::Proxy::all(proxy).map_err(|error| {
                    execution_error(&format!("invalid proxy '{proxy}': {error}"))
                })?)
            }
            // `get_proxy_url` already consulted the environment; `reqwest`
            // consults it again by itself (`system-proxy`), so the decision is
            // pinned here (divergence 1).
            _ => builder.no_proxy(),
        };
        let client = builder
            .build()
            .map_err(|error| execution_error(&format!("HTTP client build failed: {error}")))?;

        let mut request = client.request(
            reqwest::Method::from_bytes(method.as_bytes()).map_err(|error| {
                execution_error(&format!("invalid HTTP method '{method}': {error}"))
            })?,
            url,
        );
        let mut header_map = reqwest::header::HeaderMap::new();
        for (name, value) in headers {
            let Ok(name) = reqwest::header::HeaderName::from_bytes(name.as_bytes()) else {
                continue;
            };
            let Ok(value) = reqwest::header::HeaderValue::from_str(value) else {
                continue;
            };
            header_map.insert(name, value);
        }
        request = request.headers(header_map);

        let query_pairs = query_pairs(query_parameters);
        if !query_pairs.is_empty() {
            request = request.query(&query_pairs);
        }

        // `data=request_body if method in ['POST','PUT','PATCH'] else None` (:286).
        if matches!(method, "POST" | "PUT" | "PATCH") {
            if let Some(body) = request_body {
                request = match body {
                    RequestBody::Text(text) => request.body(text.clone()),
                    RequestBody::Bytes(bytes) => request.body(bytes.clone()),
                };
            }
        }

        let response = request
            .send()
            .await
            .map_err(|error| execution_error(&format!("{error}")))?;

        let status_code = i64::from(response.status().as_u16());
        let reason = response
            .status()
            .canonical_reason()
            .unwrap_or_default()
            .to_string();
        let response_url = response.url().as_str().to_string();
        let mut response_headers = HashMap::new();
        for (name, value) in response.headers() {
            if let Ok(value) = value.to_str() {
                response_headers.insert(name.as_str().to_string(), value.to_string());
            }
        }

        // `async for chunk in response.content.iter_chunked(8192)` with the
        // running size check (:292-303).
        let mut content: Vec<u8> = Vec::new();
        let max_size = self.request_params.max_response_byte_size;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = futures::StreamExt::next(&mut stream).await {
            let chunk = chunk.map_err(|error| execution_error(&format!("{error}")))?;
            content.extend_from_slice(&chunk);
            if content.len() as i64 > max_size {
                return Err(execution_error(&response_size_message(
                    content.len(),
                    max_size,
                )));
            }
        }

        // Text-like content types are decoded here; the decode failure is one
        // more attempt-level error (divergence 4).
        let content_type = response_headers
            .get("content-type")
            .map(|value| value.to_lowercase())
            .unwrap_or_default();
        let content = if TEXT_CONTENT_TYPES
            .iter()
            .any(|text_type| content_type.contains(text_type))
        {
            match String::from_utf8(content) {
                Ok(text) => ResponseContent::Text(text),
                Err(error) => return Err(execution_error(&format!("{error}"))),
            }
        } else {
            ResponseContent::Bytes(content)
        };

        Ok(RawResponse {
            status_code,
            headers: response_headers,
            content,
            url: response_url,
            reason,
        })
    }

    /// Python `process_response` (:356-418).
    pub fn process_response(&self, response: &RawResponse) -> Value {
        let status_code = response.status_code;
        let handling = &self.request_params.response_handling;

        let is_success = handling.response_code_success_codes.contains(&status_code)
            || (handling.response_code_failure_codes.is_empty()
                && (200..300).contains(&status_code));
        let is_failure =
            handling.response_code_failure_codes.contains(&status_code) || status_code >= 400;

        let content_type = response
            .headers
            .get("content-type")
            .map(|value| value.to_lowercase())
            .unwrap_or_default();
        let mut response_format = handling.response_format;
        if response_format == HttpResponseFormat::Autodetect {
            response_format = if content_type.contains("application/json") {
                HttpResponseFormat::Json
            } else if content_type.contains("text/") {
                HttpResponseFormat::Text
            } else {
                HttpResponseFormat::Binary
            };
        }

        let mut parsed_content = match response_format {
            HttpResponseFormat::Json => match as_text(&response.content) {
                Some(text) => serde_json::from_str::<Value>(&text)
                    .unwrap_or_else(|_| content_value(&response.content)),
                None => content_value(&response.content),
            },
            HttpResponseFormat::Text => content_value(&response.content),
            // `BINARY` is "already in binary format" — and `BUFFER` falls
            // through every branch upstream, so both keep the content as-is.
            HttpResponseFormat::Binary | HttpResponseFormat::Buffer => {
                content_value(&response.content)
            }
            HttpResponseFormat::Autodetect => content_value(&response.content),
        };

        if let Some(property) = &handling.response_data_property {
            if let Value::Object(map) = &parsed_content {
                if let Some(value) = map.get(property) {
                    parsed_content = value.clone();
                }
            }
        }

        let mut result = Map::new();
        result.insert("statusCode".to_string(), json!(status_code));
        result.insert(
            "headers".to_string(),
            Value::Object(
                response
                    .headers
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                    .collect(),
            ),
        );
        result.insert("body".to_string(), parsed_content);
        result.insert("url".to_string(), Value::String(response.url.clone()));
        result.insert("ok".to_string(), json!(is_success && !is_failure));

        match handling.response_mode {
            HttpResponseMode::OnSuccess if !is_success => Map::new(),
            HttpResponseMode::OnError if is_success => Map::new(),
            _ => result,
        }
        .into()
    }

    /// Python `apply_authentication` (:420-446) — Basic / Bearer / ApiKey-header
    /// only; Digest and AWS are left to upstream's own "would require
    /// additional implementation" note.
    pub fn apply_authentication(
        &self,
        headers: &mut HashMap<String, String>,
        auth_config: Option<&HttpAuthConfig>,
    ) {
        let Some(auth) = auth_config else {
            return;
        };
        match auth.type_ {
            HttpAuthType::None => {}
            HttpAuthType::Basic => {
                if let (Some(username), Some(password)) = (&auth.username, &auth.password) {
                    if !username.is_empty() && !password.is_empty() {
                        let credentials = format!("{username}:{password}");
                        let encoded = base64::engine::general_purpose::STANDARD
                            .encode(credentials.as_bytes());
                        headers.insert("Authorization".to_string(), format!("Basic {encoded}"));
                    }
                }
            }
            HttpAuthType::Bearer => {
                if let Some(token) = &auth.token {
                    if !token.is_empty() {
                        headers.insert("Authorization".to_string(), format!("Bearer {token}"));
                    }
                }
            }
            HttpAuthType::ApiKey => {
                if let Some(api_key) = &auth.api_key {
                    if !api_key.is_empty() && auth.in_location == HttpAuthLocation::Header {
                        headers.insert(auth.name.clone(), api_key.clone());
                    }
                }
            }
            HttpAuthType::Digest | HttpAuthType::Aws => {}
        }
    }

    /// Python `prepare_request_body` (:448-476) — `(body, content_type)`.
    pub fn prepare_request_body(
        &self,
        body_config: Option<&HttpRequestBodyConfig>,
    ) -> Result<(Option<RequestBody>, Option<String>), BaseError> {
        let Some(body_config) = body_config else {
            return Ok((None, None));
        };
        match body_config.content_type {
            HttpContentType::Json => {
                match body_config.json_data.as_ref().filter(|v| !is_falsy(v)) {
                    Some(json_data) => Ok((
                        Some(RequestBody::Text(json_data.to_string())),
                        Some("application/json".to_string()),
                    )),
                    None => Ok((None, None)),
                }
            }
            HttpContentType::Form => match body_config.form_data.as_ref().filter(|m| !m.is_empty())
            {
                Some(form_data) => Ok((
                    Some(RequestBody::Text(urlencode(form_data))),
                    Some("application/x-www-form-urlencoded".to_string()),
                )),
                None => Ok((None, None)),
            },
            HttpContentType::MultipartForm => {
                match body_config
                    .multipart_form
                    .as_ref()
                    .filter(|m| !m.is_empty())
                {
                    Some(multipart) => {
                        let boundary = multipart_boundary();
                        let payload = build_multipart(&boundary, multipart);
                        Ok((
                            Some(RequestBody::Bytes(payload)),
                            Some(format!("multipart/form-data; boundary={boundary}")),
                        ))
                    }
                    None => Ok((None, None)),
                }
            }
            HttpContentType::Text => match body_config.text_data.as_ref().filter(|s| !s.is_empty())
            {
                Some(text_data) => Ok((
                    Some(RequestBody::Text(text_data.clone())),
                    Some("text/plain".to_string()),
                )),
                None => Ok((None, None)),
            },
            HttpContentType::Binary => {
                match body_config.binary_data.as_ref().filter(|s| !s.is_empty()) {
                    Some(binary_data) => {
                        let bytes = base64::engine::general_purpose::STANDARD
                            .decode(binary_data)
                            .map_err(|error| {
                                execution_error(&format!(
                                    "binary_data is not valid base64: {error}"
                                ))
                            })?;
                        Ok((
                            Some(RequestBody::Bytes(bytes)),
                            Some("application/octet-stream".to_string()),
                        ))
                    }
                    None => Ok((None, None)),
                }
            }
            // `AUTO` has no branch upstream: every `elif` is skipped and the
            // tail `return None, None` answers.
            HttpContentType::Auto => Ok((None, None)),
        }
    }

    /// Python `calculate_retry_delay` (:478-492), in seconds.
    pub fn calculate_retry_delay(&self, retry_count: i64) -> f64 {
        let retry = &self.request_params.retry_config;
        let base_delay = retry.retry_delay as f64 / 1000.0;
        match retry.backoff_type {
            HttpBackoffType::Fixed => base_delay,
            HttpBackoffType::Linear => base_delay * (retry_count + 1) as f64,
            HttpBackoffType::Exponential => base_delay * 2f64.powi(retry_count as i32),
        }
    }

    /// The delay `asyncio.sleep` is handed — [`Self::calculate_retry_delay`]
    /// in `Duration` form.
    fn retry_delay(&self, retry_count: i64) -> Duration {
        let seconds = self.calculate_retry_delay(retry_count);
        Duration::from_secs_f64(seconds.max(0.0))
    }
}

/// Python truthiness for the body-branch guards (`if body_config.json_data:`
/// and friends, :456-471).
fn is_falsy(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(flag) => !*flag,
        Value::Number(number) => number.as_f64().map(|f| f == 0.0).unwrap_or(false),
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}

/// Collapse a stream-shaped input into the batch [`Value`] `invoke` takes
/// (divergence 13): each leaf stream is drained to its last frame, the nested
/// map/array shape is preserved.
async fn collapse_input(input: InputValue) -> Value {
    match input {
        InputValue::Value(value) => value,
        InputValue::Stream(mut frames) => {
            let mut last = Value::Null;
            while let Some(frame) = futures::StreamExt::next(&mut frames).await {
                match frame {
                    Ok(value) => last = value,
                    Err(error) => return json!({"error": error.message()}),
                }
            }
            last
        }
        InputValue::Map(map) => {
            let mut out = Map::new();
            for (key, value) in map {
                out.insert(key, Box::pin(collapse_input(value)).await);
            }
            Value::Object(out)
        }
        InputValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(Box::pin(collapse_input(item)).await);
            }
            Value::Array(out)
        }
    }
}

/// The text half of a [`ResponseContent`], if it is text.
fn as_text(content: &ResponseContent) -> Option<String> {
    match content {
        ResponseContent::Text(text) => Some(text.clone()),
        ResponseContent::Bytes(_) => None,
    }
}

/// A [`ResponseContent`] as the node's JSON value (binary → base64,
/// divergence 3).
fn content_value(content: &ResponseContent) -> Value {
    match content {
        ResponseContent::Text(text) => Value::String(text.clone()),
        ResponseContent::Bytes(bytes) => {
            Value::String(base64::engine::general_purpose::STANDARD.encode(bytes))
        }
    }
}

/// A header value off the inputs: a string stays as it is, anything else is
/// rendered the way `dict.update` would carry it into the request.
fn header_value_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => template_str(other),
    }
}

/// The query pairs `aiohttp`'s `params=` builds: array values repeat the key.
fn query_pairs(query_parameters: &Map<String, Value>) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (key, value) in query_parameters {
        match value {
            Value::Array(items) => {
                for item in items {
                    pairs.push((key.clone(), query_value_str(item)));
                }
            }
            other => pairs.push((key.clone(), query_value_str(other))),
        }
    }
    pairs
}

/// A query value as `aiohttp` would stringify it (bare for strings, JSON
/// otherwise — Python passes the objects through to `yarl`, which stringifies
/// the same way).
fn query_value_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `aiohttp.FormData(dict)`'s urlencoded body.
fn urlencode(fields: &Map<String, Value>) -> String {
    fields
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                urlencoding::encode(key),
                urlencoding::encode(&query_value_str(value))
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// A boundary for the hand-built multipart body (divergence 5). Not random:
/// the body is built and sent once, and a constant keeps the tests readable.
const MULTIPART_BOUNDARY: &str = "----openjiuwenHttpComponentBoundary";

fn multipart_boundary() -> String {
    MULTIPART_BOUNDARY.to_string()
}

/// The multipart body `aiohttp.FormData.add_field` would produce.
fn build_multipart(boundary: &str, fields: &Map<String, Value>) -> Vec<u8> {
    let mut body = Vec::new();
    for (key, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{key}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(query_value_str(value).as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

/// The `Response size (…) exceeds maximum allowed size (…)` message
/// (:301-302). Python's `\` line continuation keeps the next line's
/// 40-space indentation after the single space before the backslash; the port
/// spells out both so the rendered text matches byte for byte.
fn response_size_message(size: usize, max_size: i64) -> String {
    let gap = format!(" {}", " ".repeat(40));
    format!("Response size ({size} bytes) exceeds maximum allowed size{gap}({max_size} bytes)")
}

/// `inputs.get('body')` → [`HttpRequestBodyConfig`] (divergence 6): an
/// empty/absent value is "no body" upstream (`{}` is falsy).
fn parse_body_config(value: &Value) -> Option<HttpRequestBodyConfig> {
    match value {
        Value::Object(map) if !map.is_empty() => serde_json::from_value(value.clone()).ok(),
        _ => None,
    }
}

/// `inputs.get('authentication')` → [`HttpAuthConfig`] (divergence 6).
fn parse_auth_config(value: &Value) -> Option<HttpAuthConfig> {
    match value {
        Value::Object(map) if !map.is_empty() => serde_json::from_value(value.clone()).ok(),
        _ => None,
    }
}

#[async_trait]
impl ComponentExecutable for HTTPRequestExecutable {
    /// Python `invoke` (:145-153).
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(inputs).await
    }

    /// Python `stream` (:155-158) — one frame, `invoke`'s result.
    async fn stream(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let result = self.invoke_impl(inputs).await?;
        Ok(Box::pin(futures::stream::iter(vec![Ok(result)])))
    }

    /// Python `collect` (:160-163) — streaming inputs, batch output; both arms
    /// delegate to `invoke`.
    async fn collect(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(collapse_input(inputs).await).await
    }

    /// Python `transform` (:165-168) — one frame, `invoke`'s result.
    async fn transform(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let result = self.invoke_impl(collapse_input(inputs).await).await?;
        Ok(Box::pin(futures::stream::iter(vec![Ok(result)])))
    }

    /// Python's base `component_type` resolves to `""`; the port's convention
    /// is the component class name.
    fn component_type(&self) -> &str {
        "HTTPRequestComponent"
    }

    /// Python `type(executable).__name__` (vertex.py:88).
    fn class_name(&self) -> &str {
        "HTTPRequestExecutable"
    }
}

// ---- HTTPRequestComponent (http_request_component.py:494-512) ----

/// Python `HTTPRequestComponent` (:494).
pub struct HTTPRequestComponent {
    /// Python's `self.__config` (name-mangled upstream for rule G.CLS.11).
    config: HttpComponentConfig,
    /// Python `self._executable` — the memoized `executable` property (:505-509).
    executable: Mutex<Option<Arc<HTTPRequestExecutable>>>,
}

impl HTTPRequestComponent {
    /// Python `__init__` (:495-498).
    pub fn new(config: HttpComponentConfig) -> Self {
        Self {
            config,
            executable: Mutex::new(None),
        }
    }

    /// Python `config` property (:500-503).
    pub fn config(&self) -> &HttpComponentConfig {
        &self.config
    }

    /// Python `executable` property (:505-509) — memoized, so repeated reads
    /// hand back the same instance.
    pub fn executable(&self) -> Arc<HTTPRequestExecutable> {
        let mut guard = self.executable.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(|| Arc::new(HTTPRequestExecutable::new(self.config.clone())))
            .clone()
    }
}

impl ComponentComposable for HTTPRequestComponent {
    /// Python `to_executable` (:511-512) — unlike the `executable` property this
    /// one is *not* memoized, exactly as upstream.
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(HTTPRequestExecutable::new(self.config.clone()))
    }

    // `add_component` is the `ComponentComposable` default
    // (`graph.add_node(node_id, self.to_executable(), wait_for_all=…)`,
    // component.py:243-248) and upstream does not override it here.
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    // ---- test doubles ----

    /// A loopback HTTP/1.1 responder standing in for the `aiohttp` session the
    /// Python tests patch out (`test_http_component.py:146-152, 255-261`). Each accepted
    /// connection is answered with the next scripted response (the last one
    /// repeats) and its request head is recorded, so a test can assert both how
    /// many attempts were made and what was on the wire — the `TCPConnector`
    /// construction counter the retry test uses.
    struct TestServer {
        url: String,
        accepts: Arc<AtomicUsize>,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl TestServer {
        fn accepts(&self) -> usize {
            self.accepts.load(Ordering::SeqCst)
        }

        fn last_request(&self) -> String {
            self.requests
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .last()
                .cloned()
                .unwrap_or_default()
        }
    }

    fn http_response(status: u16, reason: &str, content_type: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    async fn serve(responses: Vec<String>) -> TestServer {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let accepts = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let accepts_task = Arc::clone(&accepts);
        let requests_task = Arc::clone(&requests);
        tokio::spawn(async move {
            let mut index = 0usize;
            while let Ok((mut socket, _)) = listener.accept().await {
                accepts_task.fetch_add(1, Ordering::SeqCst);
                // The request head (through the blank line). A body small
                // enough for the socket buffer is already in flight.
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    match socket.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            request.extend_from_slice(&buf[..read]);
                            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                requests_task
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(String::from_utf8_lossy(&request).into_owned());
                let response = &responses[index.min(responses.len() - 1)];
                index += 1;
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.flush().await;
                let _ = socket.shutdown().await;
            }
        });
        TestServer {
            url: format!("http://{addr}"),
            accepts,
            requests,
        }
    }

    /// Point `NO_PROXY` at loopback so the machine's proxy configuration
    /// cannot redirect the tests (`get_proxy_url` consults it first).
    fn local_env() {
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("HTTP_SSL_VERIFY", "false");
    }

    fn config(params: HttpRequestParamConfig) -> HttpComponentConfig {
        HttpComponentConfig {
            request_params: params,
            metadata: None,
        }
    }

    fn params(url: &str, method: &str) -> HttpRequestParamConfig {
        HttpRequestParamConfig {
            url: url.to_string(),
            method: method.to_string(),
            ..Default::default()
        }
    }

    /// A node session around the crate's standard mock `BaseSession`.
    fn node_session() -> NodeSessionApi {
        use crate::session::internal::NodeSession;
        let (session, _state) = crate::workflow::components::condition::testing::mock_session();
        NodeSessionApi::new(NodeSession::new(session, "test", None, false), false)
    }

    async fn invoke(executable: &HTTPRequestExecutable, inputs: Value) -> Result<Value, BaseError> {
        executable.invoke(inputs, node_session(), None).await
    }

    // ---- the imported-module tests (test_http_component.py / _comprehensive) ----

    /// `test_component_creation` / `test_basic_get_request`
    /// (test_http_component.py:33, comprehensive:22).
    #[test]
    fn component_creation_keeps_the_config() {
        let component = HTTPRequestComponent::new(config(params("https://httpbin.org/get", "GET")));
        assert_eq!(
            component.config().request_params.url,
            "https://httpbin.org/get"
        );
        assert_eq!(component.config().request_params.method, "GET");
    }

    /// `test_executable_creation` / `test_executable_methods`
    /// (test_http_component.py:57, comprehensive:155).
    #[test]
    fn executable_creation_and_memoization() {
        let component = HTTPRequestComponent::new(config(params("https://httpbin.org/get", "GET")));
        let first = component.executable();
        let second = component.executable();
        assert!(Arc::ptr_eq(&first, &second), "the property memoizes");
        // `Executable` redeclares both probes, so the call names the trait.
        assert_eq!(
            ComponentExecutable::class_name(first.as_ref()),
            "HTTPRequestExecutable"
        );
        assert_eq!(
            ComponentExecutable::component_type(first.as_ref()),
            "HTTPRequestComponent"
        );
        // `to_executable` is not memoized (upstream's two separate paths).
        assert!(!Arc::ptr_eq(
            &component.to_executable(),
            &component.to_executable()
        ));
    }

    /// `test_post_request_with_body` (comprehensive:43) and the body dialects
    /// of `prepare_request_body` (:448-476).
    #[test]
    fn prepare_request_body_covers_every_content_type() {
        let executable = HTTPRequestExecutable::new(config(params("http://x/y", "POST")));

        let json = HttpRequestBodyConfig {
            content_type: HttpContentType::Json,
            json_data: Some(json!({"key": "value", "test": true})),
            ..Default::default()
        };
        let (body, content_type) = executable.prepare_request_body(Some(&json)).expect("json");
        assert_eq!(content_type.as_deref(), Some("application/json"));
        assert_eq!(
            body,
            Some(RequestBody::Text(
                r#"{"key":"value","test":true}"#.to_string()
            ))
        );

        let form = HttpRequestBodyConfig {
            content_type: HttpContentType::Form,
            form_data: Some(
                serde_json::from_value(json!({"a": "1", "b": "two words"})).expect("map"),
            ),
            ..Default::default()
        };
        let (body, content_type) = executable.prepare_request_body(Some(&form)).expect("form");
        assert_eq!(
            content_type.as_deref(),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(
            body,
            Some(RequestBody::Text("a=1&b=two%20words".to_string()))
        );

        let multipart = HttpRequestBodyConfig {
            content_type: HttpContentType::MultipartForm,
            multipart_form: Some(serde_json::from_value(json!({"file": "data"})).expect("map")),
            ..Default::default()
        };
        let (body, content_type) = executable
            .prepare_request_body(Some(&multipart))
            .expect("multipart");
        assert_eq!(
            content_type.as_deref(),
            Some(format!("multipart/form-data; boundary={MULTIPART_BOUNDARY}").as_str())
        );
        let body = match body {
            Some(RequestBody::Bytes(bytes)) => String::from_utf8(bytes).expect("utf8"),
            other => panic!("unexpected body: {other:?}"),
        };
        assert!(body.contains(&format!("--{MULTIPART_BOUNDARY}\r\n")));
        assert!(body.contains("Content-Disposition: form-data; name=\"file\"\r\n\r\ndata\r\n"));
        assert!(body.ends_with(&format!("--{MULTIPART_BOUNDARY}--\r\n")));

        let text = HttpRequestBodyConfig {
            content_type: HttpContentType::Text,
            text_data: Some("hello".to_string()),
            ..Default::default()
        };
        let (body, content_type) = executable.prepare_request_body(Some(&text)).expect("text");
        assert_eq!(content_type.as_deref(), Some("text/plain"));
        assert_eq!(body, Some(RequestBody::Text("hello".to_string())));

        let binary = HttpRequestBodyConfig {
            content_type: HttpContentType::Binary,
            binary_data: Some(base64::engine::general_purpose::STANDARD.encode(b"\x00\x01")),
            ..Default::default()
        };
        let (body, content_type) = executable
            .prepare_request_body(Some(&binary))
            .expect("binary");
        assert_eq!(content_type.as_deref(), Some("application/octet-stream"));
        assert_eq!(body, Some(RequestBody::Bytes(vec![0, 1])));

        // No config, and a config whose branch field is unset, both answer
        // `(None, None)`.
        assert_eq!(
            executable.prepare_request_body(None).expect("none"),
            (None, None)
        );
        assert_eq!(
            executable
                .prepare_request_body(Some(&HttpRequestBodyConfig::default()))
                .expect("default"),
            (None, None)
        );
        assert_eq!(
            executable
                .prepare_request_body(Some(&HttpRequestBodyConfig {
                    content_type: HttpContentType::Auto,
                    json_data: Some(json!({"a": 1})),
                    ..Default::default()
                }))
                .expect("auto"),
            (None, None),
            "AUTO has no branch upstream"
        );
    }

    /// `test_authentication_config` (comprehensive:68) and
    /// `apply_authentication` (:420-446).
    #[test]
    fn apply_authentication_covers_the_supported_types() {
        let executable = HTTPRequestExecutable::new(config(params("http://x/y", "GET")));

        let mut headers = HashMap::new();
        executable.apply_authentication(&mut headers, None);
        assert!(
            headers.is_empty(),
            "no auth config leaves the headers alone"
        );

        let basic = HttpAuthConfig {
            type_: HttpAuthType::Basic,
            username: Some("testuser".to_string()),
            password: Some("testpass".to_string()),
            ..Default::default()
        };
        executable.apply_authentication(&mut headers, Some(&basic));
        assert_eq!(
            headers.get("Authorization").map(String::as_str),
            Some("Basic dGVzdHVzZXI6dGVzdHBhc3M=")
        );

        let bearer = HttpAuthConfig {
            type_: HttpAuthType::Bearer,
            token: Some("abc123".to_string()),
            ..Default::default()
        };
        executable.apply_authentication(&mut headers, Some(&bearer));
        assert_eq!(
            headers.get("Authorization").map(String::as_str),
            Some("Bearer abc123")
        );

        let api_key = HttpAuthConfig {
            type_: HttpAuthType::ApiKey,
            api_key: Some("secret".to_string()),
            name: "X-API-Key".to_string(),
            ..Default::default()
        };
        executable.apply_authentication(&mut headers, Some(&api_key));
        assert_eq!(headers.get("X-API-Key").map(String::as_str), Some("secret"));

        // `in_location` other than header is a documented no-op.
        let query_key = HttpAuthConfig {
            in_location: HttpAuthLocation::Query,
            ..api_key.clone()
        };
        let mut headers = HashMap::new();
        executable.apply_authentication(&mut headers, Some(&query_key));
        assert!(headers.is_empty());

        // Digest / AWS are unimplemented upstream and here.
        let digest = HttpAuthConfig {
            type_: HttpAuthType::Digest,
            username: Some("u".to_string()),
            password: Some("p".to_string()),
            ..Default::default()
        };
        let mut headers = HashMap::new();
        executable.apply_authentication(&mut headers, Some(&digest));
        assert!(headers.is_empty());
    }

    /// `test_advanced_options` (comprehensive:94) and `test_response_handling`
    /// (comprehensive:128): the two configs' field defaults.
    #[test]
    fn config_defaults_match_the_pydantic_fields() {
        let advanced = HttpAdvancedOptionsConfig::default();
        assert!(advanced.follow_redirect);
        assert!(!advanced.ignore_ssl_issues);
        assert_eq!(advanced.timeout, 10000);
        assert_eq!(advanced.max_body_length, 1048576);
        assert!(!advanced.use_stream);

        let retry = HttpRetryConfig::default();
        assert!(!retry.enabled);
        assert_eq!(retry.max_retries, 3);
        assert_eq!(retry.retry_on_status_codes, vec![429, 500, 502, 503, 504]);
        assert_eq!(retry.retry_delay, 1000);
        assert_eq!(retry.backoff_type, HttpBackoffType::Exponential);

        let handling = HttpResponseHandlingConfig::default();
        assert_eq!(handling.response_format, HttpResponseFormat::Autodetect);
        assert_eq!(
            handling.response_code_success_codes,
            vec![200, 201, 202, 204]
        );
        assert!(handling.response_code_failure_codes.is_empty());
        assert_eq!(handling.response_mode, HttpResponseMode::Full);
        assert_eq!(handling.max_redirects, 21);
        assert!(handling.throw_on_http_error);

        let rate_limit = HttpRateLimitConfig::default();
        assert!(!rate_limit.enabled);
        assert_eq!(rate_limit.requests_per_unit, 1);
        assert_eq!(rate_limit.unit, HttpRateLimitUnit::Second);

        let auth = HttpAuthConfig::default();
        assert_eq!(auth.type_, HttpAuthType::None);
        assert_eq!(auth.in_location, HttpAuthLocation::Header);
        assert_eq!(auth.name, "Authorization");

        let body = HttpRequestBodyConfig::default();
        assert_eq!(body.content_type, HttpContentType::Json);

        let params = HttpRequestParamConfig::default();
        assert_eq!(params.method, "GET");
        assert_eq!(params.timeout, 60.0);
        assert_eq!(params.max_response_byte_size, 10 * 1024 * 1024);
        assert_eq!(params.headers, HttpHeaders::Fields(HashMap::new()));
    }

    /// The `response_mode` spellings are the `Literal` strings, hyphens
    /// included (:84).
    #[test]
    fn response_mode_spellings_are_the_literal_strings() {
        assert_eq!(
            serde_json::to_value(HttpResponseMode::Full).expect("ser"),
            json!("full")
        );
        assert_eq!(
            serde_json::to_value(HttpResponseMode::OnSuccess).expect("ser"),
            json!("on-success")
        );
        assert_eq!(
            serde_json::to_value(HttpResponseMode::OnError).expect("ser"),
            json!("on-error")
        );
        assert_eq!(
            serde_json::from_value::<HttpResponseMode>(json!("on-success")).expect("de"),
            HttpResponseMode::OnSuccess
        );
        // `headers` accepts both arms of `Union[Dict[str, str], str]`.
        assert_eq!(
            serde_json::from_value::<HttpHeaders>(json!("{{head}}")).expect("de"),
            HttpHeaders::Template("{{head}}".to_string())
        );
        assert_eq!(
            serde_json::from_value::<HttpHeaders>(json!({"A": "b"})).expect("de"),
            HttpHeaders::Fields(serde_json::from_value(json!({"A": "b"})).expect("map"))
        );
        // `type` is a Python keyword; the wire name is still `type`.
        let auth: HttpAuthConfig =
            serde_json::from_value(json!({"type": "api_key", "api_key": "k"})).expect("de");
        assert_eq!(auth.type_, HttpAuthType::ApiKey);
        assert_eq!(auth.api_key.as_deref(), Some("k"));
    }

    /// `process_inputs` (:190-238): placeholder resolution, the input-side
    /// overrides, and the config-side defaults.
    #[test]
    fn process_inputs_merges_config_and_inputs() {
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: "http://example.com/{{path}}".to_string(),
            method: "get".to_string(),
            headers: HttpHeaders::Fields(
                serde_json::from_value(json!({"X-Config": "c", "X-Both": "config"})).expect("map"),
            ),
            query_parameters: serde_json::from_value(json!({"q": "{{q}}", "n": 1})).expect("map"),
            ..Default::default()
        }));

        let processed = executable.process_inputs(&json!({
            "path": "users",
            "method": "post",
            "headers": {"X-Input": "i", "X-Both": "input"},
            "query_parameters": {"extra": "e"},
            "q": "hello",
        }));

        assert_eq!(processed.url, "http://example.com/users");
        assert_eq!(processed.method, "POST");
        assert_eq!(
            processed.headers.get("X-Config").map(String::as_str),
            Some("c")
        );
        assert_eq!(
            processed.headers.get("X-Input").map(String::as_str),
            Some("i")
        );
        assert_eq!(
            processed.headers.get("X-Both").map(String::as_str),
            Some("input")
        );
        assert_eq!(processed.query_parameters.get("q"), Some(&json!("hello")));
        assert_eq!(processed.query_parameters.get("n"), Some(&json!(1)));
        assert_eq!(processed.query_parameters.get("extra"), Some(&json!("e")));
        assert_eq!(processed.body, None);
        assert_eq!(processed.authentication, None);
    }

    /// The template-string `headers` arm plus `_resolve_template_to_dict`
    /// (:178-188), including Python's `repr` spelling of the substituted
    /// container (`test_http_component.py::test_http_comp_013`).
    #[test]
    fn headers_template_resolves_python_containers() {
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: "http://example.com/post".to_string(),
            method: "POST".to_string(),
            headers: HttpHeaders::Template("{{head}}".to_string()),
            body: Some(HttpRequestBodyConfig {
                content_type: HttpContentType::Json,
                json_data: Some(json!("{{query}}".to_string())),
                ..Default::default()
            }),
            ..Default::default()
        }));

        let processed = executable.process_inputs(&json!({
            "query": {"location": "杭州", "score": 88.8},
            "head": {"Authorization": "Bearer abc123xyz", "X-API-Key": "my-secret-key"},
        }));

        assert_eq!(
            processed.headers.get("Authorization").map(String::as_str),
            Some("Bearer abc123xyz")
        );
        assert_eq!(
            processed.headers.get("X-API-Key").map(String::as_str),
            Some("my-secret-key")
        );
        let body = processed.body.expect("body");
        assert_eq!(
            body.json_data,
            Some(json!({"location": "杭州", "score": 88.8}))
        );

        // `_resolve_template_to_dict` answers `{}` for anything that is not a
        // dict literal.
        let empty = HTTPRequestExecutable::resolve_template_to_dict("not-a-dict", &json!({}));
        assert!(empty.is_empty());
        let list = HTTPRequestExecutable::resolve_template_to_dict("[1, 2]", &json!({}));
        assert!(list.is_empty());
        let dict = HTTPRequestExecutable::resolve_template_to_dict("{'a': 1}", &json!({}));
        assert_eq!(dict.get("a"), Some(&json!(1)));
    }

    /// `calculate_retry_delay` (:478-492).
    #[test]
    fn calculate_retry_delay_covers_the_three_backoffs() {
        let mut executable = HTTPRequestExecutable::new(config(params("http://x/y", "GET")));
        let retry =
            |executable: &mut HTTPRequestExecutable, backoff: HttpBackoffType, delay: i64| {
                executable.request_params.retry_config.backoff_type = backoff;
                executable.request_params.retry_config.retry_delay = delay;
            };

        retry(&mut executable, HttpBackoffType::Fixed, 1000);
        assert_eq!(executable.calculate_retry_delay(0), 1.0);
        assert_eq!(executable.calculate_retry_delay(3), 1.0);

        retry(&mut executable, HttpBackoffType::Linear, 1000);
        assert_eq!(executable.calculate_retry_delay(0), 1.0);
        assert_eq!(executable.calculate_retry_delay(2), 3.0);

        retry(&mut executable, HttpBackoffType::Exponential, 500);
        assert_eq!(executable.calculate_retry_delay(0), 0.5);
        assert_eq!(executable.calculate_retry_delay(3), 4.0);
    }

    /// `process_response` (:356-418): success/failure flags, autodetect, the
    /// property extraction and the three `response_mode`s.
    #[test]
    fn process_response_covers_the_shapes() {
        let executable = HTTPRequestExecutable::new(config(params("http://x/y", "GET")));

        let response = RawResponse {
            status_code: 200,
            headers: serde_json::from_value(json!({"content-type": "application/json"}))
                .expect("map"),
            content: ResponseContent::Text(r#"{"a": 1}"#.to_string()),
            url: "http://x/y".to_string(),
            reason: "OK".to_string(),
        };
        let result = executable.process_response(&response);
        assert_eq!(result["statusCode"], json!(200));
        assert_eq!(result["body"], json!({"a": 1}));
        assert_eq!(result["url"], json!("http://x/y"));
        assert_eq!(result["ok"], json!(true));
        assert_eq!(result["headers"]["content-type"], json!("application/json"));

        // A text body under a text content type stays a string.
        let text = RawResponse {
            headers: serde_json::from_value(json!({"content-type": "text/plain"})).expect("map"),
            content: ResponseContent::Text("hello".to_string()),
            ..response.clone()
        };
        assert_eq!(executable.process_response(&text)["body"], json!("hello"));

        // An unknown content type is BINARY → the base64 arm (divergence 3).
        let binary = RawResponse {
            headers: serde_json::from_value(json!({"content-type": "application/octet-stream"}))
                .expect("map"),
            content: ResponseContent::Bytes(vec![0, 1]),
            ..response.clone()
        };
        assert_eq!(executable.process_response(&binary)["body"], json!("AAE="));
    }

    /// `response_mode` + `response_data_property` + the failure codes.
    #[test]
    fn process_response_honours_modes_and_properties() {
        let mut handling = HttpResponseHandlingConfig::default();
        handling.response_data_property = Some("a".to_string());
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            response_handling: handling,
            ..params("http://x/y", "GET")
        }));
        // The content type has to say JSON: `AUTODETECT` reads `application/json`
        // before it will parse the body at all.
        let response = RawResponse {
            status_code: 200,
            headers: serde_json::from_value(json!({"content-type": "application/json"}))
                .expect("map"),
            content: ResponseContent::Text(r#"{"a": {"b": 2}}"#.to_string()),
            url: String::new(),
            reason: String::new(),
        };
        assert_eq!(
            executable.process_response(&response)["body"],
            json!({"b": 2}),
            "the property is extracted"
        );

        // on-success drops a failure body; on-error drops a success body.
        let mut handling = HttpResponseHandlingConfig::default();
        handling.response_mode = HttpResponseMode::OnSuccess;
        let on_success = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            response_handling: handling,
            ..params("http://x/y", "GET")
        }));
        let failed = RawResponse {
            status_code: 500,
            headers: HashMap::new(),
            content: ResponseContent::Text("boom".to_string()),
            url: String::new(),
            reason: String::new(),
        };
        assert_eq!(on_success.process_response(&failed), json!({}));
        assert_eq!(
            on_success.process_response(&response)["statusCode"],
            json!(200)
        );

        let mut handling = HttpResponseHandlingConfig::default();
        handling.response_mode = HttpResponseMode::OnError;
        let on_error = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            response_handling: handling,
            ..params("http://x/y", "GET")
        }));
        assert_eq!(on_error.process_response(&response), json!({}));
        assert_eq!(
            on_error.process_response(&failed)["ok"],
            json!(false),
            "500 is a failure by the `>= 400` arm"
        );

        // A declared success code outside 2xx is honoured.
        let mut handling = HttpResponseHandlingConfig::default();
        handling.response_code_success_codes = vec![302];
        let custom = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            response_handling: handling,
            ..params("http://x/y", "GET")
        }));
        let redirect = RawResponse {
            status_code: 302,
            ..response.clone()
        };
        assert_eq!(custom.process_response(&redirect)["ok"], json!(true));
    }

    /// `test_timeout_validation`'s pydantic bounds (:127, divergence 11).
    #[test]
    fn request_timeout_bounds_are_validated_on_demand() {
        assert!(params("http://x/y", "GET").validate().is_ok());
        let mut too_small = params("http://x/y", "GET");
        too_small.timeout = 0.5;
        assert!(too_small.validate().is_err());
        let mut too_big = params("http://x/y", "GET");
        too_big.timeout = 301.0;
        assert!(too_big.validate().is_err());
    }

    // ---- real requests against the loopback responder ----

    /// `test_start_http_request_end_in_workflow`
    /// (test_http_component.py:82-168): a GET through the whole component.
    #[tokio::test]
    async fn get_request_returns_the_processed_response() {
        local_env();
        let server = serve(vec![http_response(
            200,
            "OK",
            "application/json",
            r#"{"args":{"test":"value"}}"#,
        )])
        .await;
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: "{{url}}".to_string(),
            method: "GET".to_string(),
            advanced_options: HttpAdvancedOptionsConfig {
                ignore_ssl_issues: true,
                ..Default::default()
            },
            ..Default::default()
        }));

        let result = invoke(&executable, json!({"url": server.url}))
            .await
            .expect("request succeeds");

        assert_eq!(server.accepts(), 1);
        assert_eq!(result["statusCode"], json!(200));
        assert_eq!(result["body"], json!({"args": {"test": "value"}}));
        assert_eq!(result["ok"], json!(true));
    }

    /// The POST path: the body reaches the wire only for POST/PUT/PATCH
    /// (:286), and query parameters are appended.
    #[tokio::test]
    async fn post_request_sends_the_body_and_query() {
        local_env();
        let server = serve(vec![http_response(200, "OK", "application/json", "{}")]).await;
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: format!("{}/post", server.url),
            method: "POST".to_string(),
            query_parameters: serde_json::from_value(json!({"q": "{{q}}", "list": [1, 2]}))
                .expect("map"),
            body: Some(HttpRequestBodyConfig {
                content_type: HttpContentType::Json,
                json_data: Some(json!({"key": "value"})),
                ..Default::default()
            }),
            ..Default::default()
        }));

        invoke(&executable, json!({"q": "hello world"}))
            .await
            .expect("request succeeds");

        let request = server.last_request();
        let head = request.split("\r\n\r\n").next().unwrap_or_default();
        // Key order is Python's: `serde_json`'s `preserve_order` feature makes
        // `Value::Object` an `IndexMap`, so the query keeps the declared order
        // — Python hands the dict straight to `aiohttp`'s `params=` (:284),
        // which `yarl` renders in dict insertion order. Array values repeat
        // the key in order. Spaces are `+` (both `serde_urlencoded` and
        // `yarl`, which `aiohttp` routes `params=` through, form-encode the
        // query that way).
        assert!(
            head.starts_with("POST /post?q=hello+world&list=1&list=2 HTTP/1.1"),
            "{head}"
        );
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(request.ends_with(r#"{"key":"value"}"#), "{request}");
    }

    /// A GET does not send the body, even when one is configured (:286).
    #[tokio::test]
    async fn get_request_omits_the_body() {
        local_env();
        let server = serve(vec![http_response(200, "OK", "text/plain", "ok")]).await;
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: server.url.clone(),
            method: "GET".to_string(),
            body: Some(HttpRequestBodyConfig {
                content_type: HttpContentType::Json,
                json_data: Some(json!({"key": "value"})),
                ..Default::default()
            }),
            ..Default::default()
        }));

        invoke(&executable, json!({}))
            .await
            .expect("request succeeds");

        let request = server.last_request();
        assert!(!request.contains("key"), "{request}");
    }

    /// `test_retry_count_and_timeout_session_handling`
    /// (test_http_component.py:170-276): 1 initial attempt + 2 retries, each
    /// with its own connector (here: its own client).
    #[tokio::test]
    async fn retry_loop_rebuilds_the_client_for_every_attempt() {
        local_env();
        let server = serve(vec![
            http_response(500, "Internal Server Error", "text/plain", "boom"),
            http_response(500, "Internal Server Error", "text/plain", "boom"),
            http_response(500, "Internal Server Error", "text/plain", "boom"),
        ])
        .await;
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: "{{url}}".to_string(),
            method: "GET".to_string(),
            timeout: 5.0,
            retry_config: HttpRetryConfig {
                enabled: true,
                max_retries: 2,
                retry_delay: 1,
                retry_on_status_codes: vec![500, 502, 503, 504, 429],
                backoff_type: HttpBackoffType::Fixed,
            },
            ..Default::default()
        }));

        let result = invoke(&executable, json!({"url": server.url}))
            .await
            .expect("the last attempt is answered");

        assert_eq!(
            server.accepts(),
            3,
            "1 initial attempt + 2 retries, each on a fresh client"
        );
        assert_eq!(result["statusCode"], json!(500));
        assert_eq!(result["ok"], json!(false));
    }

    /// The retry loop's other arm: a transport-level failure is retried, then
    /// re-raised as `HTTP request failed: …` (:337-352).
    #[tokio::test]
    async fn transport_failure_retries_then_reports_the_wrapped_error() {
        local_env();
        // Nothing is listening: bind, take the port, drop the listener.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        drop(listener);

        let mut params = params(&url, "GET");
        params.retry_config = HttpRetryConfig {
            enabled: true,
            max_retries: 1,
            retry_delay: 1,
            ..Default::default()
        };
        let executable = HTTPRequestExecutable::new(config(params));

        let error = invoke(&executable, json!({}))
            .await
            .expect_err("the connection is refused");

        assert_eq!(error.code(), StatusCode::ComponentToolExecutionError.code());
        assert!(
            error.message().contains("HTTP request failed:"),
            "unexpected message: {}",
            error.message()
        );
    }

    /// No retry configured → one attempt, and the failure surfaces the same
    /// way (:337-352's `else` arm on the first pass).
    #[tokio::test]
    async fn a_disabled_retry_config_means_one_attempt() {
        local_env();
        let server = serve(vec![http_response(
            503,
            "Service Unavailable",
            "text/plain",
            "nope",
        )])
        .await;
        let executable = HTTPRequestExecutable::new(config(params(&server.url, "GET")));

        let result = invoke(&executable, json!({}))
            .await
            .expect("503 is answered, not raised");

        assert_eq!(server.accepts(), 1);
        assert_eq!(result["statusCode"], json!(503));
    }

    /// An oversized body trips `max_response_byte_size` mid-stream, and the
    /// error is the wrapped `HTTP request failed: …` (:292-303, :346-352).
    #[tokio::test]
    async fn oversized_response_is_reported() {
        local_env();
        let body = "x".repeat(9000);
        let server = serve(vec![http_response(200, "OK", "text/plain", &body)]).await;
        let mut params = params(&server.url, "GET");
        params.max_response_byte_size = 8192;
        let executable = HTTPRequestExecutable::new(config(params));

        let error = invoke(&executable, json!({}))
            .await
            .expect_err("the size guard trips");

        assert_eq!(error.code(), StatusCode::ComponentToolExecutionError.code());
        assert!(
            error
                .message()
                .contains("Response size (8192 bytes) exceeds maximum allowed size")
                || error.message().contains("exceeds maximum allowed size"),
            "unexpected message: {}",
            error.message()
        );
    }

    /// Basic auth reaches the wire, and the inputs' `headers` merge over the
    /// config's (:205-212, :420-446).
    #[tokio::test]
    async fn authentication_and_input_headers_reach_the_wire() {
        local_env();
        let server = serve(vec![http_response(200, "OK", "application/json", "{}")]).await;
        let executable = HTTPRequestExecutable::new(config(HttpRequestParamConfig {
            url: server.url.clone(),
            method: "GET".to_string(),
            headers: HttpHeaders::Fields(
                serde_json::from_value(json!({"X-Config": "c"})).expect("map"),
            ),
            authentication: Some(HttpAuthConfig {
                type_: HttpAuthType::Basic,
                username: Some("testuser".to_string()),
                password: Some("testpass".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        }));

        invoke(&executable, json!({"headers": {"X-Input": "i"}}))
            .await
            .expect("request succeeds");

        let request = server.last_request();
        assert!(
            request.contains("authorization: Basic dGVzdHVzZXI6dGVzdHBhc3M="),
            "{request}"
        );
        assert!(request.contains("x-config: c"), "{request}");
        assert!(request.contains("x-input: i"), "{request}");
    }

    /// `stream` / `collect` / `transform` all delegate to `invoke`
    /// (:155-168).
    #[tokio::test]
    async fn stream_collect_and_transform_delegate_to_invoke() {
        local_env();
        let server = serve(vec![http_response(200, "OK", "text/plain", "hello")]).await;
        let executable = HTTPRequestExecutable::new(config(params(&server.url, "GET")));

        let collected = executable
            .collect(InputValue::Value(json!({})), node_session(), None)
            .await
            .expect("collect");
        assert_eq!(collected["body"], json!("hello"));

        let mut stream = executable
            .stream(json!({}), node_session(), None)
            .await
            .expect("stream");
        let frame = futures::StreamExt::next(&mut stream)
            .await
            .expect("one frame")
            .expect("ok");
        assert_eq!(frame["body"], json!("hello"));
        assert!(futures::StreamExt::next(&mut stream).await.is_none());

        let mut transformed = executable
            .transform(InputValue::Value(json!({})), node_session(), None)
            .await
            .expect("transform");
        let frame = futures::StreamExt::next(&mut transformed)
            .await
            .expect("one frame")
            .expect("ok");
        assert_eq!(frame["statusCode"], json!(200));
        assert_eq!(
            server.accepts(),
            3,
            "each ability method sends its own request"
        );
    }

    /// The end-to-end wiring the Python suite's workflow test covers
    /// (test_http_component.py:82-168), through the component's
    /// `ComponentComposable` face.
    #[test]
    fn component_wiring_registers_the_node() {
        let component = HTTPRequestComponent::new(config(params("http://example.com/x", "GET")));
        let mut graph = crate::graph::graph::PregelGraph::new();
        component
            .add_component(&mut graph, "http", false)
            .expect("add component");
        assert!(graph.get_nodes().contains_key("http"));
    }
}
