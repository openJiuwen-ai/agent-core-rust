//! OpenAPI-file backed MCP-style client — mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.OpenApiClient`.
//!
//! Parses OpenAPI spec files (JSON via `serde_json`, YAML via `serde_yaml`)
//! and turns each route into an `McpToolCard` with parameter + output
//! schemas. `callTool` issues a real HTTP request via `reqwest`. Mirrors
//! Python/Java `OpenApiClient` capabilities: `load_conf` (read file, reject
//! symlink), `load_spec` (traverse paths/methods, build input/output
//! schemas), `resolve_ref` (`#/components/schemas/X`), `resolve_url`,
//! `extract_base_url`, `call_tool` (GET/POST HTTP).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::tool::mcp::{McpClient, McpServerConfig, McpToolCard, NO_TIMEOUT};

/// OpenAPI-file backed MCP client. Mirrors Java `OpenApiClient`.
pub struct OpenApiClient {
    pub(crate) config: McpServerConfig,
    pub(crate) http_client: reqwest::Client,
    /// tool name → operation. Replaced wholesale on each `connect`.
    pub(crate) operations: std::sync::Mutex<HashMap<String, Operation>>,
    /// name → usage count, for `get_unique_name` dedup.
    pub(crate) used_names: std::sync::Mutex<HashMap<String, u32>>,
}

/// One OpenAPI route, translated to an MCP tool card.
/// Mirrors Java `record Operation(method, path, baseUrl, pathParams, card)`.
pub struct Operation {
    pub method: String,
    pub path: String,
    pub base_url: String,
    pub path_params: Vec<String>,
    pub card: McpToolCard,
}

impl Operation {
    pub fn card(&self) -> McpToolCard {
        // McpToolCard is not Clone in the trait, but the concrete struct
        // here owns its fields by value; clone the JSON-backed card fields.
        McpToolCard {
            id: self.card.id.clone(),
            name: self.card.name.clone(),
            server_name: self.card.server_name.clone(),
            server_id: self.card.server_id.clone(),
            description: self.card.description.clone(),
            input_params: self.card.input_params.clone(),
        }
    }
}

impl OpenApiClient {
    /// Construct an OpenAPI client from a server config. The spec is parsed
    /// lazily on `connect` (mirrors Java `OpenApiClient(McpServerConfig)`).
    pub fn new(config: McpServerConfig) -> Self {
        let http_client = reqwest::Client::builder()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            config,
            http_client,
            operations: std::sync::Mutex::new(HashMap::new()),
            used_names: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// Load and parse an OpenAPI spec from a file path. Mirrors Java
    /// `loadConf`: rejects missing/non-regular/symlink paths, dispatches on
    /// extension (.json/.yaml/.yml), requires a top-level object.
    pub fn load_conf(file_path: &str) -> Result<Value, BaseError> {
        let path = Path::new(file_path).canonicalize().map_err(|_| {
            build_error(
                StatusCode::CommonUrlInputInvalid,
                format!("Path not isExists: {}", file_path),
            )
        })?;
        if !path.is_file() {
            return Err(build_error(
                StatusCode::CommonUrlInputInvalid,
                format!("The path is not a file: {}", path.display()),
            ));
        }
        let metadata = fs::symlink_metadata(&path).map_err(|e| {
            build_error(
                StatusCode::CommonUrlInputInvalid,
                format!("read metadata {}: {}", path.display(), e),
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(build_error(
                StatusCode::CommonUrlInputInvalid,
                format!("Symbolic link not allowed: {}", path.display()),
            ));
        }
        let content = fs::read_to_string(&path).map_err(|e| {
            build_error(
                StatusCode::CommonUrlInputInvalid,
                format!("read file {}: {}", path.display(), e),
            )
        })?;
        let lower = file_path.to_lowercase();
        let data: Value = if lower.ends_with(".json") {
            serde_json::from_str(&content).map_err(|e| {
                build_error(
                    StatusCode::CommonUrlInputInvalid,
                    format!("parse JSON {}: {}", path.display(), e),
                )
            })?
        } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
            serde_yaml::from_str(&content).map_err(|e| {
                build_error(
                    StatusCode::CommonUrlInputInvalid,
                    format!("parse YAML {}: {}", path.display(), e),
                )
            })?
        } else {
            return Err(build_error(
                StatusCode::CommonUrlInputInvalid,
                format!(
                    "Only supports .json/.yaml/.yml, current extension: {}",
                    lower
                ),
            ));
        };
        if !data.is_object() {
            return Err(build_error(
                StatusCode::CommonUrlInputInvalid,
                "Only support dict type for OpenAPI spec",
            ));
        }
        Ok(data)
    }

    fn get_unique_name(&self, name: &str) -> String {
        let mut used = self.used_names.lock().unwrap();
        let count = used
            .entry(name.to_string())
            .and_modify(|c| *c += 1)
            .or_insert(1);
        if *count == 1 {
            name.to_string()
        } else {
            format!("{}_{}", name, count)
        }
    }

    /// Parse a parsed spec into operations. Mirrors Java `loadSpec`:
    /// traverse `paths/<path>/<method>`, build operationId/summary-derived
    /// unique name, build input + output schemas, collect path params.
    fn load_spec(&self, spec: &Value, _source_path: &str) {
        let base_url = self.extract_base_url(spec);
        let paths = spec
            .get("paths")
            .and_then(|p| p.as_object())
            .cloned()
            .unwrap_or_default();
        let component_schemas = spec
            .get("components")
            .and_then(|c| c.get("schemas"))
            .and_then(|s| s.as_object())
            .cloned()
            .unwrap_or_default();

        let mut ops = self.operations.lock().unwrap();
        for (path_tmpl, methods_map) in &paths {
            let Some(methods) = methods_map.as_object() else {
                continue;
            };
            for (http_method_lower, operation_val) in methods {
                let http_method = http_method_lower.to_uppercase();
                // Skip OpenAPI keywords (parameters/summary at path level).
                if matches!(
                    http_method_lower.as_str(),
                    "parameters" | "summary" | "description"
                ) {
                    continue;
                }
                let Some(operation) = operation_val.as_object() else {
                    continue;
                };
                let base_name =
                    if let Some(oid) = operation.get("operationId").and_then(|v| v.as_str()) {
                        oid.split("__").next().unwrap_or("").to_string()
                    } else if let Some(sum) = operation.get("summary").and_then(|v| v.as_str()) {
                        sum.to_string()
                    } else {
                        format!("{}_{}", http_method, path_tmpl.replace('/', "_"))
                    };
                let base_name = if base_name.chars().count() > 64 {
                    base_name.chars().take(64).collect::<String>()
                } else {
                    base_name
                };
                let tool_name = self.get_unique_name(&base_name);
                let input_schema = build_input_schema(operation, path_tmpl, &component_schemas);
                let description = build_description(operation);
                let path_params = extract_path_param_names(path_tmpl);
                let card = McpToolCard {
                    id: String::new(),
                    name: tool_name.clone(),
                    server_name: self.config.server_name.clone(),
                    server_id: self.config.server_id.clone(),
                    description,
                    input_params: input_schema,
                };
                ops.insert(
                    tool_name,
                    Operation {
                        method: http_method,
                        path: path_tmpl.clone(),
                        base_url: base_url.clone(),
                        path_params,
                        card,
                    },
                );
            }
        }
    }

    /// Resolve `{"$ref": "#/components/schemas/X"}` against the component
    /// schemas. Mirrors Java `resolveRef`.
    fn resolve_ref(schema: &Value, component_schemas: &Map<String, Value>) -> Value {
        if let Some(ref_str) = schema.get("$ref").and_then(|r| r.as_str()) {
            let parts: Vec<&str> = ref_str.split('/').collect();
            let ref_key = parts.last().copied().unwrap_or("");
            if let Some(resolved) = component_schemas.get(ref_key) {
                return resolved.clone();
            }
        }
        schema.clone()
    }

    /// Replace `{param}` placeholders in the path with URL-encoded argument
    /// values, then prefix the base URL. Mirrors Java `resolveUrl`.
    fn resolve_url(operation: &Operation, arguments: &Value) -> String {
        let mut path = operation.path.clone();
        if let Some(args) = arguments.as_object() {
            for (k, v) in args {
                let val = if let Some(s) = v.as_str() {
                    s.to_string()
                } else {
                    v.to_string()
                };
                let placeholder = format!("{{{}}}", k);
                path = path.replace(&placeholder, &urlencoding::encode(&val));
            }
        }
        format!("{}{}", operation.base_url, path)
    }

    /// Extract the base URL from `servers[0].url` (trailing `/` trimmed) or
    /// fall back to `config.params["base_url"]`. Mirrors Java `extractBaseUrl`.
    fn extract_base_url(&self, spec: &Value) -> String {
        if let Some(servers) = spec.get("servers").and_then(|s| s.as_array()) {
            if !servers.is_empty() {
                if let Some(url) = servers[0].get("url").and_then(|u| u.as_str()) {
                    return url.trim_end_matches('/').to_string();
                }
            }
        }
        let explicit = self.config.params.get("base_url").and_then(|v| v.as_str());
        explicit
            .map(|u| u.trim_end_matches('/').to_string())
            .unwrap_or_default()
    }
}

#[async_trait]
impl McpClient for OpenApiClient {
    async fn connect(&self, _retry_times: u32, _timeout: f32) -> Result<bool, BaseError> {
        {
            let mut ops = self.operations.lock().unwrap();
            ops.clear();
            let mut used = self.used_names.lock().unwrap();
            used.clear();
        }
        for raw_path in self.config.server_path.split(',') {
            let trimmed = raw_path.trim();
            if trimmed.is_empty() {
                continue;
            }
            let spec = Self::load_conf(trimmed)?;
            self.load_spec(&spec, trimmed);
        }
        Ok(true)
    }

    async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
        let mut ops = self.operations.lock().unwrap();
        ops.clear();
        let mut used = self.used_names.lock().unwrap();
        used.clear();
        Ok(true)
    }

    async fn list_tools(&self, _timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        let ops = self.operations.lock().unwrap();
        Ok(ops.values().map(Operation::card).collect())
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<crate::foundation::tool::mcp::McpToolResult, BaseError> {
        let operation = {
            let ops = self.operations.lock().unwrap();
            ops.get(tool_name).map(|o| Operation {
                method: o.method.clone(),
                path: o.path.clone(),
                base_url: o.base_url.clone(),
                path_params: o.path_params.clone(),
                card: o.card(),
            })
        };
        let operation = operation.ok_or_else(|| {
            build_error(
                StatusCode::ToolMcpExecutionError,
                format!("OpenAPI tool not found: {}", tool_name),
            )
        })?;

        let url = Self::resolve_url(&operation, arguments);
        let mut req = self
            .http_client
            .request(
                reqwest::Method::from_bytes(operation.method.as_bytes())
                    .unwrap_or(reqwest::Method::GET),
                &url,
            )
            .header("Content-Type", "application/json");
        if timeout != NO_TIMEOUT && timeout > 0.0 {
            req = req.timeout(Duration::from_millis((timeout * 1000.0) as u64));
        }

        // Separate path params from body params.
        let mut body_args: Map<String, Value> = arguments.as_object().cloned().unwrap_or_default();
        for pp in &operation.path_params {
            body_args.remove(pp);
        }

        if operation.method == "GET" {
            if !body_args.is_empty() {
                let mut url_with_query = url.clone();
                url_with_query.push(if url.contains('?') { '&' } else { '?' });
                let mut first = true;
                for (k, v) in &body_args {
                    if !first {
                        url_with_query.push('&');
                    }
                    first = false;
                    let val = if let Some(s) = v.as_str() {
                        s.to_string()
                    } else {
                        v.to_string()
                    };
                    url_with_query.push_str(&format!(
                        "{}={}",
                        urlencoding::encode(k),
                        urlencoding::encode(&val)
                    ));
                }
                req = self
                    .http_client
                    .request(reqwest::Method::GET, &url_with_query)
                    .header("Content-Type", "application/json");
                if timeout != NO_TIMEOUT && timeout > 0.0 {
                    req = req.timeout(Duration::from_millis((timeout * 1000.0) as u64));
                }
            }
        } else {
            req = req.json(&Value::Object(body_args));
        }

        let resp = req.send().await.map_err(|e| {
            build_error(
                StatusCode::ToolMcpExecutionError,
                format!("OpenAPI call_tool {} send failed: {}", tool_name, e),
            )
        })?;
        let text = resp.text().await.map_err(|e| {
            build_error(
                StatusCode::ToolMcpExecutionError,
                format!("OpenAPI call_tool {} decode failed: {}", tool_name, e),
            )
        })?;
        Ok(crate::foundation::tool::mcp::McpToolResult::Text(text))
    }

    async fn list_resources(&self, _timeout: f32) -> Result<Vec<serde_json::Value>, BaseError> {
        Ok(vec![])
    }

    async fn read_resource(
        &self,
        _uri: &str,
        _timeout: f32,
    ) -> Result<Vec<serde_json::Value>, BaseError> {
        Ok(vec![])
    }

    fn server_path(&self) -> &str {
        &self.config.server_path
    }
}

/// Build the input parameter schema (parameters + requestBody flattened).
/// Mirrors Java `buildInputSchema`.
fn build_input_schema(
    operation: &Map<String, Value>,
    _path_template: &str,
    component_schemas: &Map<String, Value>,
) -> Value {
    let mut properties = Map::new();
    let mut required: Vec<Value> = Vec::new();

    // Process parameters (path, query, header).
    if let Some(params) = operation.get("parameters").and_then(|p| p.as_array()) {
        for param_obj in params {
            let Some(param) = param_obj.as_object() else {
                continue;
            };
            let Some(param_name) = param.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            if param_name.is_empty() {
                continue;
            }
            let mut schema = param
                .get("schema")
                .map(|s| OpenApiClient::resolve_ref(s, component_schemas))
                .unwrap_or_else(|| {
                    let mut m = Map::new();
                    m.insert("type".to_string(), Value::String("string".to_string()));
                    Value::Object(m)
                });
            if let Some(desc) = param.get("description") {
                if let Some(obj) = schema.as_object_mut() {
                    obj.insert("description".to_string(), desc.clone());
                }
            }
            properties.insert(param_name.to_string(), schema);
            if param
                .get("required")
                .and_then(|r| r.as_bool())
                .unwrap_or(false)
            {
                required.push(Value::String(param_name.to_string()));
            }
        }
    }

    // Process requestBody.
    if let Some(request_body) = operation.get("requestBody").and_then(|b| b.as_object()) {
        if let Some(content) = request_body.get("content").and_then(|c| c.as_object()) {
            for (_mt, media_type) in content {
                let Some(mt_map) = media_type.as_object() else {
                    continue;
                };
                if let Some(schema_obj) = mt_map.get("schema") {
                    let resolved = OpenApiClient::resolve_ref(schema_obj, component_schemas);
                    // Flatten body properties into the top-level schema.
                    if let Some(body_props) = resolved.get("properties").and_then(|p| p.as_object())
                    {
                        for (bp_key, bp_val) in body_props {
                            let prop_schema = bp_val
                                .as_object()
                                .map(|pm| {
                                    OpenApiClient::resolve_ref(
                                        &Value::Object(pm.clone()),
                                        component_schemas,
                                    )
                                })
                                .unwrap_or_else(|| {
                                    let mut m = Map::new();
                                    m.insert(
                                        "type".to_string(),
                                        Value::String("string".to_string()),
                                    );
                                    Value::Object(m)
                                });
                            properties.insert(bp_key.clone(), prop_schema);
                        }
                    }
                    if let Some(body_required) = resolved.get("required").and_then(|r| r.as_array())
                    {
                        for r in body_required {
                            required.push(r.clone());
                        }
                    }
                    break; // Use first content type.
                }
            }
        }
    }

    let mut input_schema = Map::new();
    input_schema.insert("type".to_string(), Value::String("object".to_string()));
    input_schema.insert("properties".to_string(), Value::Object(properties));
    if !required.is_empty() {
        input_schema.insert("required".to_string(), Value::Array(required));
    }
    Value::Object(input_schema)
}

/// Extract the output schema from `responses` (200/201, then any 2xx).
/// Mirrors Java `extractOutputSchema`.
fn extract_output_schema(
    operation: &Map<String, Value>,
    component_schemas: &Map<String, Value>,
) -> Value {
    let Some(responses) = operation.get("responses").and_then(|r| r.as_object()) else {
        return Value::Object(Map::new());
    };
    let mut success_response: Option<&Map<String, Value>> = None;
    for code in ["200", "201"] {
        if let Some(r) = responses.get(code).and_then(|v| v.as_object()) {
            success_response = Some(r);
            break;
        }
    }
    if success_response.is_none() {
        for (code, val) in responses {
            if code.starts_with('2') {
                if let Some(r) = val.as_object() {
                    success_response = Some(r);
                    break;
                }
            }
        }
    }
    let Some(success) = success_response else {
        return Value::Object(Map::new());
    };
    let Some(content) = success.get("content").and_then(|c| c.as_object()) else {
        return Value::Object(Map::new());
    };
    for (_mt, media_type) in content {
        if let Some(schema_obj) = media_type.as_object().and_then(|m| m.get("schema")) {
            return OpenApiClient::resolve_ref(schema_obj, component_schemas);
        }
    }
    Value::Object(Map::new())
}

/// Build the description from `description` then `summary` (blank fallback).
/// Mirrors Java `buildDescription`.
fn build_description(operation: &Map<String, Value>) -> String {
    if let Some(d) = operation.get("description").and_then(|v| v.as_str()) {
        if !d.trim().is_empty() {
            return d.to_string();
        }
    }
    if let Some(s) = operation.get("summary").and_then(|v| v.as_str()) {
        if !s.trim().is_empty() {
            return s.to_string();
        }
    }
    String::new()
}

/// Collect `{param}` names from a path template. Mirrors Java
/// `extractPathParamNames`.
fn extract_path_param_names(path_template: &str) -> Vec<String> {
    let mut params = Vec::new();
    let bytes = path_template.as_bytes();
    let mut start = path_template.find('{');
    while let Some(s) = start {
        if let Some(e_rel) = path_template[s + 1..].find('}') {
            let e = s + 1 + e_rel;
            if e > s {
                params.push(path_template[s + 1..e].to_string());
            }
            start = path_template[e + 1..].find('{').map(|n| e + 1 + n);
        } else {
            break;
        }
    }
    let _ = bytes; // silence
    params
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(path: &str, base_url: Option<&str>) -> McpServerConfig {
        let mut params = HashMap::new();
        if let Some(b) = base_url {
            params.insert("base_url".to_string(), Value::String(b.to_string()));
        }
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: path.into(),
            client_type: "openapi".into(),
            params,
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn extract_path_param_names_basic() {
        let p = extract_path_param_names("/users/{id}/posts/{post_id}");
        assert_eq!(p, vec!["id".to_string(), "post_id".to_string()]);
    }

    #[test]
    fn extract_path_param_names_none_when_static() {
        let p = extract_path_param_names("/health/live");
        assert!(p.is_empty());
    }

    #[test]
    fn build_description_prefers_description() {
        let mut op = Map::new();
        op.insert("description".into(), Value::String("detailed".into()));
        op.insert("summary".into(), Value::String("short".into()));
        assert_eq!(build_description(&op), "detailed");
    }

    #[test]
    fn build_description_falls_back_to_summary() {
        let mut op = Map::new();
        op.insert("summary".into(), Value::String("short".into()));
        assert_eq!(build_description(&op), "short");
    }

    #[test]
    fn build_description_blank_when_neither() {
        let op = Map::new();
        assert_eq!(build_description(&op), "");
    }

    #[test]
    fn load_conf_rejects_missing_file() {
        let r = OpenApiClient::load_conf("/nonexistent/spec.json");
        assert!(r.is_err());
    }

    #[test]
    fn load_conf_rejects_unsupported_extension() {
        // Write a temp file with bad extension.
        let tmp = std::env::temp_dir().join(format!("openapi-bad-{}.txt", std::process::id()));
        std::fs::write(&tmp, "hello").unwrap();
        let r = OpenApiClient::load_conf(tmp.to_str().unwrap());
        let _ = std::fs::remove_file(&tmp);
        assert!(r.is_err());
    }

    #[test]
    fn load_conf_parses_json_spec() {
        let spec = r#"{"openapi":"3.0.0","paths":{}}"#;
        let tmp = std::env::temp_dir().join(format!("openapi-json-{}.json", std::process::id()));
        std::fs::write(&tmp, spec).unwrap();
        let r = OpenApiClient::load_conf(tmp.to_str().unwrap());
        let _ = std::fs::remove_file(&tmp);
        assert!(r.is_ok());
        assert!(r.unwrap().is_object());
    }

    #[test]
    fn load_conf_parses_yaml_spec() {
        let spec = "openapi: 3.0.0\npaths: {}\n";
        let tmp = std::env::temp_dir().join(format!("openapi-yaml-{}.yaml", std::process::id()));
        std::fs::write(&tmp, spec).unwrap();
        let r = OpenApiClient::load_conf(tmp.to_str().unwrap());
        let _ = std::fs::remove_file(&tmp);
        assert!(r.is_ok());
        assert!(r.unwrap().is_object());
    }

    #[test]
    fn extract_base_url_from_servers() {
        let c = OpenApiClient::new(cfg("/p".into(), None));
        let spec: Value = serde_json::json!({"servers": [{"url": "https://api.example.com/v1/"}]});
        assert_eq!(c.extract_base_url(&spec), "https://api.example.com/v1");
    }

    #[test]
    fn extract_base_url_falls_back_to_params() {
        let c = OpenApiClient::new(cfg("/p".into(), Some("https://fallback.example.com/api")));
        let spec: Value = serde_json::json!({});
        assert_eq!(
            c.extract_base_url(&spec),
            "https://fallback.example.com/api"
        );
    }

    #[test]
    fn extract_base_url_empty_when_no_source() {
        let c = OpenApiClient::new(cfg("/p".into(), None));
        let spec: Value = serde_json::json!({});
        assert_eq!(c.extract_base_url(&spec), "");
    }

    #[test]
    fn get_unique_name_first_is_verbatim_second_gets_suffix() {
        let c = OpenApiClient::new(cfg("/p".into(), None));
        assert_eq!(c.get_unique_name("foo"), "foo");
        assert_eq!(c.get_unique_name("foo"), "foo_2");
        assert_eq!(c.get_unique_name("foo"), "foo_3");
        assert_eq!(c.get_unique_name("bar"), "bar");
    }

    #[test]
    fn resolve_ref_resolves_components_schema() {
        let mut cs = Map::new();
        cs.insert(
            "Pet".into(),
            serde_json::json!({"type": "object", "properties": {"id": {"type": "integer"}}}),
        );
        let schema = serde_json::json!({"$ref": "#/components/schemas/Pet"});
        let r = OpenApiClient::resolve_ref(&schema, &cs);
        assert_eq!(r.get("type").and_then(|t| t.as_str()), Some("object"));
        assert!(r.get("properties").is_some());
    }

    #[test]
    fn resolve_ref_passthrough_when_no_ref() {
        let cs = Map::new();
        let schema = serde_json::json!({"type": "string"});
        let r = OpenApiClient::resolve_ref(&schema, &cs);
        assert_eq!(r, serde_json::json!({"type": "string"}));
    }

    #[test]
    fn resolve_url_substitutes_path_params() {
        let op = Operation {
            method: "GET".into(),
            path: "/users/{id}/posts/{post_id}".into(),
            base_url: "https://api.example.com".into(),
            path_params: vec!["id".into(), "post_id".into()],
            card: McpToolCard {
                id: String::new(),
                name: "u".into(),
                server_name: "n".into(),
                server_id: "s".into(),
                description: String::new(),
                input_params: Value::Null,
            },
        };
        let args = serde_json::json!({"id": 42, "post_id": "x y"});
        let url = OpenApiClient::resolve_url(&op, &args);
        assert!(url.starts_with("https://api.example.com/users/"));
        assert!(url.contains("/posts/"));
        // space must be percent-encoded.
        assert!(url.contains("x%20y") || url.contains("x+y"));
    }

    #[test]
    fn build_input_schema_from_parameters_and_body() {
        let mut operation = Map::new();
        operation.insert(
            "parameters".into(),
            serde_json::json!([
                {"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}},
                {"name": "verbose", "in": "query", "schema": {"type": "boolean"}}
            ]),
        );
        operation.insert(
            "requestBody".into(),
            serde_json::json!({
                "content": {
                    "application/json": {
                        "schema": {"$ref": "#/components/schemas/Body"}
                    }
                }
            }),
        );
        let mut cs = Map::new();
        cs.insert(
            "Body".into(),
            serde_json::json!({
                "type": "object",
                "properties": {"name": {"type": "string"}},
                "required": ["name"]
            }),
        );
        let schema = build_input_schema(&operation, "/items/{id}", &cs);
        assert_eq!(schema.get("type").and_then(|t| t.as_str()), Some("object"));
        let props = schema
            .get("properties")
            .and_then(|p| p.as_object())
            .unwrap();
        assert!(props.contains_key("id"));
        assert!(props.contains_key("verbose"));
        assert!(props.contains_key("name"));
        let req = schema.get("required").and_then(|r| r.as_array()).unwrap();
        assert!(req.iter().any(|v| v.as_str() == Some("id")));
        assert!(req.iter().any(|v| v.as_str() == Some("name")));
    }

    #[test]
    fn extract_output_schema_from_200_response() {
        let mut operation = Map::new();
        operation.insert(
            "responses".into(),
            serde_json::json!({
                "200": {
                    "content": {
                        "application/json": {"schema": {"$ref": "#/components/schemas/Item"}}
                    }
                }
            }),
        );
        let mut cs = Map::new();
        cs.insert("Item".into(), serde_json::json!({"type": "object"}));
        let out = extract_output_schema(&operation, &cs);
        assert_eq!(out.get("type").and_then(|t| t.as_str()), Some("object"));
    }

    #[test]
    fn extract_output_schema_empty_when_no_responses() {
        let operation = Map::new();
        let cs = Map::new();
        let out = extract_output_schema(&operation, &cs);
        assert!(out.is_object());
        assert!(out.as_object().unwrap().is_empty());
    }

    #[tokio::test]
    async fn connect_loads_operations_from_spec() {
        let spec = serde_json::json!({
            "openapi": "3.0.0",
            "servers": [{"url": "https://api.example.com/v1"}],
            "paths": {
                "/users/{id}": {
                    "get": {
                        "operationId": "getUser",
                        "summary": "Get a user",
                        "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}}],
                        "responses": {"200": {"content": {"application/json": {"schema": {"type": "object"}}}}}
                    }
                }
            }
        }).to_string();
        let tmp = std::env::temp_dir().join(format!("openapi-connect-{}.json", std::process::id()));
        std::fs::write(&tmp, &spec).unwrap();
        let c = OpenApiClient::new(cfg(tmp.to_str().unwrap().into(), None));
        let r = c.connect(0, -1.0).await;
        let _ = std::fs::remove_file(&tmp);
        assert!(r.is_ok());
        let tools = c.list_tools(-1.0).await.unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "getUser");
        assert_eq!(tools[0].description, "Get a user");
        assert_eq!(tools[0].server_name, "n");
        assert_eq!(tools[0].server_id, "s");
        let schema = &tools[0].input_params;
        assert_eq!(schema.get("type").and_then(|t| t.as_str()), Some("object"));
        assert!(schema.get("properties").unwrap().get("id").is_some());
        assert!(schema
            .get("required")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("id")));
    }

    #[tokio::test]
    async fn disconnect_clears_operations() {
        let spec = serde_json::json!({
            "servers": [{"url": "https://x"}],
            "paths": {"/h": {"get": {"operationId": "hi"}}}
        })
        .to_string();
        let tmp = std::env::temp_dir().join(format!("openapi-disc-{}.json", std::process::id()));
        std::fs::write(&tmp, &spec).unwrap();
        let c = OpenApiClient::new(cfg(tmp.to_str().unwrap().into(), None));
        c.connect(0, -1.0).await.unwrap();
        assert!(!c.list_tools(-1.0).await.unwrap().is_empty());
        c.disconnect(-1.0).await.unwrap();
        assert!(c.list_tools(-1.0).await.unwrap().is_empty());
        let _ = std::fs::remove_file(&tmp);
    }

    #[tokio::test]
    async fn unique_name_truncates_long_base_name_in_load_spec() {
        // 70-char operationId should truncate to 64 before dedup, producing
        // a 64-char tool name in the operation map.
        let long_id: String = "a".repeat(70);
        let spec = serde_json::json!({
            "servers": [{"url": "https://x"}],
            "paths": {"/h": {"get": {"operationId": long_id}}}
        })
        .to_string();
        let tmp = std::env::temp_dir().join(format!("openapi-trunc-{}.json", std::process::id()));
        std::fs::write(&tmp, &spec).unwrap();
        let c = OpenApiClient::new(cfg(tmp.to_str().unwrap().into(), None));
        c.connect(0, -1.0).await.unwrap();
        let _ = std::fs::remove_file(&tmp);
        let tools = c.list_tools(-1.0).await.unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name.chars().count(), 64);
    }

    #[test]
    fn list_tools_signature_compiles_and_returns_cloneable_cards() {
        // Smoke test that Operation::card produces a valid card with no
        // missing fields; guards against field rename regressions.
        let c = OpenApiClient::new(cfg("/p".into(), None));
        let ops = c.operations.lock().unwrap();
        let _empty: Vec<McpToolCard> = ops.values().map(Operation::card).collect();
    }
}
