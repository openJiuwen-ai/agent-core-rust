//! tool 模块测试迁移。
//!
//! 迁移自 Java：
//! - `tool/ToolCardTest.java` → `ToolCard` + `ToolInfo`
//! - `tool/function/LocalFunctionTest.java` → `LocalFunction` (impl `Tool`)
//! - `tool/mcp/McpToolTest.java` → `McpTool` / `McpToolCard` / `McpServerConfig` / `McpClient`
//! - `tool/service_api/ApiParamMapperTest.java` → `ApiParamMapper` + `ApiParamLocation`
//! - `tool/service_api/RestfulApiTest.java` → `RestfulApi` + `RestfulApiCard`（仅卡片与构造/stream）
//! - `tool/service_api/parser/ResponseParserTest.java` → `JsonResponseParser` / `TextResponseParser` /
//!   `GzipDecompressor` / `DeflateDecompressor` / `ParserRegistry`
//!
//! ## 迁移说明 / 差异
//! - `ToolCard`/`McpToolCard`/`McpServerConfig` 在 Rust 无 Java 式 builder，用结构体字面量 /
//!   `new(..)` 构造。
//! - Java 子类通过 `map` / `List` 动态返回；Rust 统一用 `serde_json::Value`。
//! - `LocalFunction`/`McpTool`/`RestfulApi` 的 `invoke` 是异步的（`#[tokio::test]` + `.await`）。
//! - `McpServerConfig` 默认 `client_type`：Java 为 `"sse"`，Rust 为 `"stdio"`（serde 默认）。
//!   已按 Rust 实际默认值断言并记录。
//! - `RestfulApiTest` 的网络 invoke 用例（Java 起本地 `HttpServer`）跳过：Rust
//!   `RestfulApi::new` 经 `check_url_is_valid` 默认开启 SSRF 保护，拒绝回环/内网 IP，
//!   Java 用例通过关闭 `SSRF_PROTECT_ENABLED` 规避，Rust 无等价开关。只迁移卡片构造、
//!   校验与 `stream` 不支持等离线用例。
//! - `LocalFunction` Java 的 `getFunc`/`null` 校验用例跳过（Rust 无对应暴露）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use flate2::{write::{DeflateEncoder, GzEncoder}, Compression};
use std::io::Write;

use openjiuwen_core::common::exception::{BaseError, StatusCode};
use openjiuwen_core::common::schema::BaseCard;
use openjiuwen_core::foundation::tool::function::LocalFunction;
use openjiuwen_core::foundation::tool::mcp::{McpClient, McpServerConfig, McpTool, McpToolCard, McpToolResult, NO_TIMEOUT};
use openjiuwen_core::foundation::tool::service_api::api_param::{ApiParamLocation, ApiParamMapper};
use openjiuwen_core::foundation::tool::service_api::parser::{
    BaseResponseDecompressor, BaseResponseParser, DeflateDecompressor, GzipDecompressor,
    JsonResponseParser, ParserRegistry, TextResponseParser,
};
use openjiuwen_core::foundation::tool::service_api::restful_api::RestfulApi;
use openjiuwen_core::foundation::tool::service_api::restful_api_card::RestfulApiCard;
use openjiuwen_core::foundation::tool::tool_card::{Tool, ToolCard};
use openjiuwen_core::foundation::tool::tool_info::{McpToolInfo, ToolInfo};

fn gzip_compress(data: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn deflate_compress(data: &[u8]) -> Vec<u8> {
    let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

// ============================== ToolCard / ToolInfo ==============================

#[cfg(test)]
mod tool_card_tests {
    use super::*;

    #[test]
    fn tool_card_builder_creates_card() {
        let input_params = serde_json::json!({
            "type": "object",
            "properties": {
                "a": {"description": "first arg", "type": "integer"},
                "b": {"description": "second arg", "type": "integer"}
            },
            "required": ["a", "b"]
        });
        let card = ToolCard::new("", "local_sub", "local function for sub").with_params(input_params);
        assert_eq!(card.name(), "local_sub");
        assert_eq!(card.description(), "local function for sub");
        assert!(card.input_params.is_object());
    }

    #[test]
    fn tool_card_holds_id() {
        let card = ToolCard::new("card-1", "test", "test card");
        assert!(!card.id().is_empty());
    }

    #[test]
    fn tool_card_default_input_params_is_empty_object() {
        let card = ToolCard::new("", "test", "test");
        assert!(card.input_params.is_object());
        assert!(card.input_params.as_object().unwrap().is_empty());
    }

    #[test]
    fn tool_info_from_card() {
        let input_params = serde_json::json!({
            "type": "object",
            "properties": {
                "a": {"description": "first arg", "type": "integer"},
                "b": {"description": "second arg", "type": "integer"}
            },
            "required": ["a", "b"]
        });
        let card = ToolCard::new("", "local_sub", "local function for sub").with_params(input_params.clone());
        let info = card.tool_info();
        assert_eq!(info.name, "local_sub");
        assert_eq!(info.description, "local function for sub");
        assert_eq!(info.parameters, input_params);
    }

    #[test]
    fn tool_info_defaults_via_serde() {
        let info: ToolInfo = serde_json::from_str("{}").unwrap();
        assert_eq!(info.type_, "function");
        assert_eq!(info.name, "");
        assert_eq!(info.description, "");
        assert!(info.parameters.is_object());
        assert!(info.parameters.as_object().unwrap().is_empty());
    }

    #[test]
    fn tool_info_complex_nested_parameters() {
        let parameters = serde_json::json!({
            "type": "object",
            "properties": {
                "title": {"type": "string", "description": "title"},
                "products": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string", "description": "商品名称"},
                            "sales": {"type": "integer", "default": 0, "description": "销量"},
                            "price": {"type": "number", "default": 1.0, "description": "价格"}
                        }
                    },
                    "description": "products"
                }
            },
            "required": ["title", "products"]
        });
        let info = ToolInfo::new("summarize", "汇总商品信息", parameters.clone());
        assert_eq!(info.name, "summarize");
        assert_eq!(info.description, "汇总商品信息");
        let props = info.parameters["properties"].as_object().unwrap();
        assert!(props.contains_key("title"));
        assert!(props.contains_key("products"));
        assert_eq!(props["products"]["type"], "array");
    }

    #[test]
    fn tool_info_equality() {
        let params = serde_json::json!({"type": "object", "properties": {"x": {"type": "string"}}});
        let info1 = ToolInfo::new("test", "test tool", params.clone());
        let info2 = ToolInfo::new("test", "test tool", params.clone());
        assert_eq!(info1, info2);
    }
}

// ============================== LocalFunction ==============================

#[cfg(test)]
mod local_function_tests {
    use super::*;

    #[tokio::test]
    async fn valid_construction() {
        let card = ToolCard::new("", "add", "Add two numbers");
        let tool = LocalFunction::new(card, |_| Ok(serde_json::json!(0)));
        assert_eq!(tool.card().name(), "add");
        assert_eq!(tool.card().description(), "Add two numbers");
    }

    #[tokio::test]
    async fn invoke_subtraction() {
        let card = ToolCard::new("", "local_sub", "local function for sub");
        let sub = LocalFunction::new(card, |inputs| {
            let a = inputs["a"].as_i64().unwrap_or(0);
            let b = inputs["b"].as_i64().unwrap_or(0);
            Ok(serde_json::json!(a - b))
        });
        let result = sub.invoke(serde_json::json!({"a": 5, "b": 1})).await.unwrap();
        assert_eq!(result, serde_json::json!(4));
    }

    #[tokio::test]
    async fn invoke_addition() {
        let card = ToolCard::new("", "add", "Add two numbers");
        let add = LocalFunction::new(card, |inputs| {
            let a = inputs["a"].as_i64().unwrap_or(0);
            let b = inputs["b"].as_i64().unwrap_or(0);
            Ok(serde_json::json!(a + b))
        });
        let result = add.invoke(serde_json::json!({"a": 3, "b": 7})).await.unwrap();
        assert_eq!(result, serde_json::json!(10));
    }

    #[tokio::test]
    async fn invoke_complex_input() {
        let card = ToolCard::new("", "summarize", "汇总商品信息");
        let summarize = LocalFunction::new(card, |inputs| {
            let mut total = 0.0;
            if let Some(products) = inputs["products"].as_array() {
                for p in products {
                    let price = p["price"].as_f64().unwrap_or(0.0);
                    let sales = p["sales"].as_i64().unwrap_or(0) as f64;
                    total += price * sales;
                }
            }
            Ok(serde_json::json!(total))
        });
        let input = serde_json::json!({
            "title": "水果信息汇总",
            "products": [
                {"name": "苹果", "sales": 2, "price": 1.5},
                {"name": "香蕉", "sales": 4, "price": 1.0}
            ]
        });
        let result = summarize.invoke(input).await.unwrap();
        // 1.5*2 + 1.0*4 = 7.0
        assert_eq!(result, serde_json::json!(7.0));
    }

    #[tokio::test]
    async fn tool_info_via_card() {
        let input_params = serde_json::json!({
            "type": "object",
            "properties": {
                "a": {"description": "first arg", "type": "integer"},
                "b": {"description": "second arg", "type": "integer"}
            },
            "required": ["a", "b"]
        });
        let card = ToolCard::new("", "local_sub", "local function for sub").with_params(input_params.clone());
        let sub = LocalFunction::new(card, |_| Ok(serde_json::json!(0)));
        let info = sub.card().tool_info();
        assert_eq!(info.name, "local_sub");
        assert_eq!(info.description, "local function for sub");
        assert_eq!(info.parameters, input_params);
    }

    #[tokio::test]
    async fn stream_rejects_non_generator() {
        let card = ToolCard::new("", "test", "test");
        let tool = LocalFunction::new(card, |_| Ok(serde_json::json!("single result")));
        let chunks = tool.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].is_err());
        assert_eq!(chunks[0].as_ref().unwrap_err().status(), StatusCode::ToolStreamNotSupported);
    }

    #[tokio::test]
    async fn stream_returns_array_as_chunks() {
        let items = serde_json::json!(["a", "b", "c"]);
        let card = ToolCard::new("", "test", "test");
        let tool = LocalFunction::new(card, move |_| Ok(items.clone()));
        let chunks = tool.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 3);
        for c in chunks {
            assert!(c.is_ok());
        }
    }

    #[tokio::test]
    async fn stream_converts_iterable_to_chunks() {
        let items = serde_json::json!([1, 2, 3]);
        let card = ToolCard::new("", "test", "test");
        let tool = LocalFunction::new(card, move |_| Ok(items.clone()));
        let chunks = tool.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 3);
        for (i, c) in chunks.iter().enumerate() {
            assert_eq!(c.as_ref().unwrap(), &serde_json::json!((i as i64) + 1));
        }
    }
}

// ============================== McpServerConfig / McpToolCard / McpTool ==============================

#[cfg(test)]
mod mcp_tests {
    use super::*;

    fn server_cfg(name: &str, path: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: "srv1".to_string(),
            server_name: name.to_string(),
            server_path: path.to_string(),
            client_type: "stdio".to_string(),
            params: HashMap::new(),
            auth_headers: HashMap::new(),
            auth_query_params: HashMap::new(),
            // 生码演进适配：McpServerConfig 新增 verify_ssl / ssl_cert 字段
            // （对齐 Java wire 契约，见 crates/openjiuwen-core/src/foundation/
            // tool/mcp/mcp_server_config.rs），补默认值：verify_ssl=true、ssl_cert=None。
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    fn mcp_card() -> McpToolCard {
        McpToolCard {
            base: BaseCard::with_id("", "browser_navigate", "Navigate to URL"),
            server_name: "test-server".to_string(),
            server_id: String::new(),
            input_params: serde_json::json!({}),
        }
    }

    #[test]
    fn default_client_type_is_sse() {
        // Java 默认 "sse"；Rust serde 默认对齐 Java 为 "sse"。
        let cfg: McpServerConfig =
            serde_json::from_str(r#"{"server_id":"s","server_name":"n","server_path":"p"}"#).unwrap();
        assert_eq!(cfg.client_type, "sse");
    }

    #[test]
    fn custom_values_are_accepted() {
        let mut cfg = server_cfg("my-server", "http://localhost:3000/mcp");
        cfg.client_type = "streamable_http".to_string();
        cfg.auth_headers.insert("Authorization".to_string(), "Bearer token".to_string());
        cfg.auth_query_params.insert("ak".to_string(), "demo-ak".to_string());
        cfg.params.insert("key".to_string(), serde_json::json!("value"));
        assert_eq!(cfg.server_name, "my-server");
        assert_eq!(cfg.server_path, "http://localhost:3000/mcp");
        assert_eq!(cfg.client_type, "streamable_http");
        assert_eq!(cfg.auth_headers["Authorization"], "Bearer token");
        assert_eq!(cfg.auth_query_params["ak"], "demo-ak");
        assert_eq!(cfg.params["key"], "value");
    }

    #[test]
    fn no_timeout_constant_is_minus_one() {
        assert_eq!(NO_TIMEOUT, -1.0 as f32);
    }

    #[test]
    fn default_empty_maps() {
        let cfg: McpServerConfig =
            serde_json::from_str(r#"{"server_id":"s","server_name":"test","server_path":"http://localhost"}"#).unwrap();
        assert!(cfg.auth_headers.is_empty());
        assert!(cfg.auth_query_params.is_empty());
        assert!(cfg.params.is_empty());
    }

    #[test]
    fn mcp_tool_card_stores_server_name() {
        let card = mcp_card();
        assert_eq!(card.name(), "browser_navigate");
        assert_eq!(card.description(), "Navigate to URL");
        assert_eq!(card.server_name, "test-server");
    }

    #[test]
    fn mcp_tool_card_default_server_id_is_empty() {
        let mut card = mcp_card();
        card.base.name = "test".to_string();
        card.base.description = "test".to_string();
        assert_eq!(card.server_id, "");
    }

    #[test]
    fn mcp_tool_card_tool_info() {
        let mut card = mcp_card();
        card.base.name = "browser_extract_text".to_string();
        card.base.description = "Extract page text".to_string();
        card.server_name = "mcp-server".to_string();
        card.input_params = serde_json::json!({"type": "object"});
        let info: McpToolInfo = card.tool_info();
        assert_eq!(info.name, "browser_extract_text");
        assert_eq!(info.description, "Extract page text");
        assert_eq!(info.server_name, "mcp-server");
        assert_eq!(info.parameters, serde_json::json!({"type": "object"}));
    }

    #[test]
    fn mcp_tool_card_holds_id() {
        let mut card = mcp_card();
        card.base.id = "mcp-tool-1".to_string();
        assert!(!card.id().is_empty());
    }

    /// 简单 mock MCP 客户端，记录最近一次调用。
    struct MockMcpClient {
        result: String,
        last_tool: Mutex<Option<String>>,
        last_args: Mutex<Option<serde_json::Value>>,
    }

    impl MockMcpClient {
        fn new(result: &str) -> Self {
            Self {
                result: result.to_string(),
                last_tool: Mutex::new(None),
                last_args: Mutex::new(None),
            }
        }
    }

    #[async_trait]
    impl McpClient for MockMcpClient {
        async fn connect(&self, _retry_times: u32, _timeout: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn list_tools(&self, _timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
            Ok(Vec::new())
        }
        async fn call_tool(
            &self,
            tool_name: &str,
            arguments: &serde_json::Value,
            _timeout: f32,
        ) -> Result<McpToolResult, BaseError> {
            *self.last_tool.lock().unwrap() = Some(tool_name.to_string());
            *self.last_args.lock().unwrap() = Some(arguments.clone());
            Ok(McpToolResult::Text(self.result.clone()))
        }
        fn server_path(&self) -> &str {
            "http://127.0.0.1:8930/mcp"
        }
    }

    #[tokio::test]
    async fn mcp_tool_invoke_delegates_to_client() {
        let client = Arc::new(MockMcpClient::new("navigation completed"));
        let card = mcp_card();
        let tool = McpTool::new(client.clone(), card, "test.browser_navigate".to_string(), None);
        let result = tool.invoke(serde_json::json!({"url": "https://example.com"})).await.unwrap();
        assert_eq!(result["result"], "navigation completed");
        assert_eq!(*client.last_tool.lock().unwrap(), Some("browser_navigate".to_string()));
        assert_eq!(*client.last_args.lock().unwrap(), Some(serde_json::json!({"url": "https://example.com"})));
    }

    #[tokio::test]
    async fn mcp_tool_invoke_null_inputs_uses_empty_map() {
        let client = Arc::new(MockMcpClient::new("ok"));
        let mut card = mcp_card();
        card.base.name = "test_tool".to_string();
        card.base.description = "test".to_string();
        let tool = McpTool::new(client.clone(), card, "test.test_tool".to_string(), None);
        let result = tool.invoke(serde_json::Value::Null).await.unwrap();
        assert!(result["result"] == "ok");
        let args = client.last_args.lock().unwrap().clone().unwrap();
        assert!(args.is_object());
        assert!(args.as_object().unwrap().is_empty());
    }

    #[tokio::test]
    async fn mcp_tool_stream_is_not_supported() {
        let client = Arc::new(MockMcpClient::new("ok"));
        let mut card = mcp_card();
        card.base.name = "test_tool".to_string();
        card.base.description = "test".to_string();
        let tool = McpTool::new(client, card, "test.test_tool".to_string(), None);
        let chunks = tool.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].is_err());
        assert_eq!(chunks[0].as_ref().unwrap_err().status(), StatusCode::ToolStreamNotSupported);
    }

    #[tokio::test]
    async fn mcp_tool_get_card() {
        let client = Arc::new(MockMcpClient::new("ok"));
        let card = mcp_card();
        let tool = McpTool::new(client, card, "test.browser_navigate".to_string(), None);
        assert_eq!(tool.card().name(), "browser_navigate");
        assert_eq!(tool.card().description(), "Navigate to URL");
    }
}

// ============================== ApiParamMapper / ApiParamLocation ==============================

#[cfg(test)]
mod api_param_mapper_tests {
    use super::*;

    const SCHEMA: &str = r#"{
        "type": "object",
        "properties": {
            "id":        {"type": "integer", "location": "path"},
            "name":      {"type": "string",  "location": "query"},
            "age":       {"type": "integer", "location": "query"},
            "data":      {"type": "object",  "location": "body"},
            "auth_token":{"type": "string",  "location": "header"}
        }
    }"#;

    fn schema() -> serde_json::Value {
        serde_json::from_str(SCHEMA).unwrap()
    }

    #[test]
    fn map_distributes_params_to_locations() {
        let mapper = ApiParamMapper::new(schema(), serde_json::Value::Null, serde_json::Value::Null, serde_json::Value::Null);
        let inputs = serde_json::json!({
            "id": 123, "name": "John", "age": 30,
            "data": {"key": "value"}, "auth_token": "abc123"
        });
        let result = mapper.map(&inputs, ApiParamLocation::Body);
        assert_eq!(result[&ApiParamLocation::Path], serde_json::json!({"id": 123}));
        assert_eq!(result[&ApiParamLocation::Query], serde_json::json!({"name": "John", "age": 30}));
        assert_eq!(result[&ApiParamLocation::Body], serde_json::json!({"data": {"key": "value"}}));
        assert_eq!(result[&ApiParamLocation::Header], serde_json::json!({"auth_token": "abc123"}));
    }

    #[test]
    fn map_with_default_values_merges() {
        let mapper = ApiParamMapper::new(
            schema(),
            serde_json::json!({"lang": "en", "format": "json"}),
            serde_json::json!({"X-API-Key": "test-key"}),
            serde_json::json!({"version": "v1"}),
        );
        let inputs = serde_json::json!({"id": 123, "name": "John"});
        let result = mapper.map(&inputs, ApiParamLocation::Body);
        assert_eq!(result[&ApiParamLocation::Path]["version"], "v1");
        assert_eq!(result[&ApiParamLocation::Path]["id"], 123);
        assert_eq!(result[&ApiParamLocation::Query]["lang"], "en");
        assert_eq!(result[&ApiParamLocation::Query]["format"], "json");
        assert_eq!(result[&ApiParamLocation::Query]["name"], "John");
        assert_eq!(result[&ApiParamLocation::Header]["X-API-Key"], "test-key");
        assert!(result[&ApiParamLocation::Body].as_object().unwrap().is_empty());
    }

    #[test]
    fn map_input_overrides_defaults() {
        let mapper = ApiParamMapper::new(
            schema(),
            serde_json::json!({"lang": "en", "name": "Default Name"}),
            serde_json::Value::Null,
            serde_json::json!({"id": 999, "version": "v1"}),
        );
        let inputs = serde_json::json!({"id": 123, "name": "Actual Name"});
        let result = mapper.map(&inputs, ApiParamLocation::Body);
        assert_eq!(result[&ApiParamLocation::Path]["id"], 123);
        assert_eq!(result[&ApiParamLocation::Path]["version"], "v1");
        assert_eq!(result[&ApiParamLocation::Query]["name"], "Actual Name");
        assert_eq!(result[&ApiParamLocation::Query]["lang"], "en");
    }

    #[test]
    fn map_null_schema_routes_all_to_default_location() {
        let mapper = ApiParamMapper::new(serde_json::Value::Null, serde_json::Value::Null, serde_json::Value::Null, serde_json::Value::Null);
        let inputs = serde_json::json!({"key1": "val1", "key2": "val2"});
        let result = mapper.map(&inputs, ApiParamLocation::Body);
        assert_eq!(result[&ApiParamLocation::Body], serde_json::json!({"key1": "val1", "key2": "val2"}));
    }

    #[test]
    fn map_empty_inputs_returns_only_defaults() {
        let mapper = ApiParamMapper::new(
            schema(),
            serde_json::json!({"lang": "en"}),
            serde_json::json!({"X-Key": "abc"}),
            serde_json::Value::Null,
        );
        let result = mapper.map(&serde_json::json!({}), ApiParamLocation::Body);
        assert_eq!(result[&ApiParamLocation::Query], serde_json::json!({"lang": "en"}));
        assert_eq!(result[&ApiParamLocation::Header], serde_json::json!({"X-Key": "abc"}));
        assert!(result[&ApiParamLocation::Path].as_object().unwrap().is_empty());
        assert!(result[&ApiParamLocation::Body].as_object().unwrap().is_empty());
    }

    #[test]
    fn from_string_returns_correct_locations() {
        assert_eq!(ApiParamLocation::from_string("query"), ApiParamLocation::Query);
        assert_eq!(ApiParamLocation::from_string("path"), ApiParamLocation::Path);
        assert_eq!(ApiParamLocation::from_string("body"), ApiParamLocation::Body);
        assert_eq!(ApiParamLocation::from_string("header"), ApiParamLocation::Header);
    }

    #[test]
    fn from_string_case_insensitive() {
        assert_eq!(ApiParamLocation::from_string("QUERY"), ApiParamLocation::Query);
        assert_eq!(ApiParamLocation::from_string("Header"), ApiParamLocation::Header);
    }

    #[test]
    fn from_string_defaults_to_body_for_unknown() {
        assert_eq!(ApiParamLocation::from_string("unknown"), ApiParamLocation::Body);
        assert_eq!(ApiParamLocation::from_string(""), ApiParamLocation::Body);
    }
}

// ============================== RestfulApi / RestfulApiCard ==============================

#[cfg(test)]
mod restful_api_tests {
    use super::*;

    #[test]
    fn restful_api_card_tool_info() {
        let input_params = serde_json::json!({
            "type": "object",
            "properties": {"test": {"description": "test", "type": "string", "default": "123"}},
            "required": ["test"]
        });
        let card = RestfulApiCard::builder()
            .name("test")
            .description("test")
            .input_params(input_params)
            .url("http://127.0.0.1:8000")
            .method("GET")
            .build();
        let info = card.card.tool_info();
        assert_eq!(info.name, "test");
        assert_eq!(info.description, "test");
        assert_eq!(info.parameters["type"], "object");
    }

    #[test]
    fn restful_api_card_default_method_is_post() {
        let card = RestfulApiCard::builder()
            .name("test")
            .description("test")
            .url("http://example.com")
            .build();
        assert_eq!(card.method, "POST");
    }

    #[test]
    fn restful_api_card_default_timeout_is_60() {
        let card = RestfulApiCard::builder().name("test").description("test").url("http://example.com").build();
        assert_eq!(card.timeout, 60.0);
    }

    #[test]
    fn restful_api_card_default_max_response_byte_size_is_10mb() {
        let card = RestfulApiCard::builder().name("test").description("test").url("http://example.com").build();
        assert_eq!(card.max_response_byte_size, 10 * 1024 * 1024);
    }

    #[test]
    fn restful_api_card_custom_headers_queries_paths() {
        let card = RestfulApiCard::builder()
            .name("test")
            .description("test")
            .url("http://example.com")
            .headers(serde_json::json!({"Authorization": "Bearer token"}))
            .queries(serde_json::json!({"page": 1}))
            .paths(serde_json::json!({"version": "v1"}))
            .build();
        assert_eq!(card.headers, serde_json::json!({"Authorization": "Bearer token"}));
        assert_eq!(card.queries, serde_json::json!({"page": 1}));
        assert_eq!(card.paths, serde_json::json!({"version": "v1"}));
    }

    #[test]
    fn restful_api_valid_construction() {
        let card = RestfulApiCard::builder()
            .name("test_api")
            .description("Test API")
            .url("http://example.com/api/test")
            .method("POST")
            .build();
        let api = RestfulApi::new(card).unwrap();
        assert_eq!(api.card().name(), "test_api");
    }

    #[tokio::test]
    async fn restful_api_stream_is_not_supported() {
        // 127.0.0.1 为内网 IP，构造会被 SSRF 校验拒绝——用 example.com 验证 stream 行为。
        let card = RestfulApiCard::builder()
            .name("test_api")
            .description("Test API")
            .url("http://example.com/api/test")
            .method("GET")
            .build();
        let api = RestfulApi::new(card).unwrap();
        let chunks = api.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].is_err());
        assert_eq!(chunks[0].as_ref().unwrap_err().status(), StatusCode::ToolStreamNotSupported);
    }
}

// ============================== ResponseParser ==============================

#[cfg(test)]
mod response_parser_tests {
    use super::*;

    fn json_parser() -> JsonResponseParser {
        JsonResponseParser::new()
    }

    fn text_parser() -> TextResponseParser {
        TextResponseParser::new()
    }

    #[test]
    fn json_can_parse_true_for_json_types() {
        let p = json_parser();
        assert!(p.can_parse("application/json", 200, None));
        assert!(p.can_parse("text/json", 200, None));
        assert!(p.can_parse("application/json; charset=utf-8", 200, None));
        assert!(p.can_parse("application/javascript", 200, None));
    }

    #[test]
    fn json_can_parse_false_for_non_json() {
        let p = json_parser();
        assert!(!p.can_parse("text/plain", 200, None));
        assert!(!p.can_parse("text/html", 200, None));
    }

    #[test]
    fn json_parse_valid_json() {
        let body = br#"{"code": 200, "message": "success"}"#;
        let result = json_parser().parse(body, "application/json").unwrap();
        assert_eq!(result["code"], 200);
        assert_eq!(result["message"], "success");
    }

    #[test]
    fn json_parse_nested_structure() {
        let body = br#"{"data": {"id": 123, "name": "test_user", "status": "active"}}"#;
        let result = json_parser().parse(body, "application/json").unwrap();
        assert_eq!(result["data"]["id"], 123);
        assert_eq!(result["data"]["name"], "test_user");
        assert_eq!(result["data"]["status"], "active");
    }

    #[test]
    fn json_parse_empty_bytes_returns_empty_object() {
        let result = json_parser().parse(&[], "application/json").unwrap();
        assert!(result.is_object());
        assert!(result.as_object().unwrap().is_empty());
    }

    #[test]
    fn json_parse_invalid_json_errors() {
        let body = b"{invalid: json, missing: quotes}";
        assert!(json_parser().parse(body, "application/json").is_err());
    }

    #[test]
    fn text_can_parse_true_for_text_types() {
        let p = text_parser();
        assert!(p.can_parse("text/plain", 200, None));
        assert!(p.can_parse("text/html", 200, None));
        assert!(p.can_parse("text/xml", 200, None));
        assert!(p.can_parse("application/xml", 200, None));
        assert!(p.can_parse("text/csv", 200, None));
    }

    #[test]
    fn text_can_parse_wildcard() {
        assert!(text_parser().can_parse("text/anything", 200, None));
    }

    #[test]
    fn text_parse_plain_text() {
        let body = b"Operation completed successfully";
        let result = text_parser().parse(body, "text/plain").unwrap();
        assert_eq!(result, serde_json::Value::String("Operation completed successfully".to_string()));
    }

    #[test]
    fn text_parse_html() {
        let body = b"<html><body><h1>Hello World</h1></body></html>";
        let result = text_parser().parse(body, "text/html").unwrap();
        assert_eq!(result, serde_json::Value::String("<html><body><h1>Hello World</h1></body></html>".to_string()));
    }

    #[test]
    fn text_parse_xml() {
        let body = br#"<?xml version="1.0"?><response><status>success</status></response>"#;
        let result = text_parser().parse(body, "application/xml").unwrap();
        assert_eq!(result, serde_json::Value::String(
            r#"<?xml version="1.0"?><response><status>success</status></response>"#.to_string()));
    }

    #[test]
    fn text_parse_empty_returns_empty_string() {
        assert_eq!(text_parser().parse(&[], "text/plain").unwrap(), serde_json::Value::String(String::new()));
    }

    #[test]
    fn text_decode_bytes_utf8_charset() {
        let data = "测试数据".as_bytes();
        let result = text_parser().parse(data, "text/plain; charset=utf-8").unwrap();
        assert_eq!(result, serde_json::Value::String("测试数据".to_string()));
    }

    #[test]
    fn text_decode_bytes_default_charset() {
        let result = text_parser().parse(b"hello", "text/plain").unwrap();
        assert_eq!(result, serde_json::Value::String("hello".to_string()));
    }

    #[test]
    fn gzip_can_decompress_gzip_and_x_gzip() {
        let d = GzipDecompressor::new();
        assert!(d.can_decompress("gzip"));
        assert!(d.can_decompress("x-gzip"));
        assert!(d.can_decompress("GZIP"));
        assert!(d.can_decompress("Gzip"));
        assert!(!d.can_decompress("deflate"));
        assert!(!d.can_decompress(""));
    }

    #[test]
    fn gzip_decompress_valid_data() {
        let original = "{\"status\": \"success\", \"data\": \"hello world\"}";
        let compressed = gzip_compress(original.as_bytes());
        let decompressed = GzipDecompressor::new().decompress(&compressed).unwrap();
        assert_eq!(String::from_utf8_lossy(&decompressed), original);
    }

    #[test]
    fn gzip_decompress_invalid_data_errors() {
        assert!(GzipDecompressor::new().decompress(b"not gzip data").is_err());
    }

    #[test]
    fn deflate_can_decompress_only_deflate() {
        let d = DeflateDecompressor::new();
        assert!(d.can_decompress("deflate"));
        assert!(d.can_decompress("DEFLATE"));
        assert!(d.can_decompress("Deflate"));
        assert!(!d.can_decompress("gzip"));
        assert!(!d.can_decompress(""));
    }

    #[test]
    fn deflate_decompress_valid_data() {
        let original = "{\"message\": \"deflate test data\"}";
        let compressed = deflate_compress(original.as_bytes());
        let decompressed = DeflateDecompressor::new().decompress(&compressed).unwrap();
        assert_eq!(String::from_utf8_lossy(&decompressed), original);
    }

    #[test]
    fn parser_registry_is_singleton() {
        let a = ParserRegistry::instance() as *const _ as usize;
        let b = ParserRegistry::instance() as *const _ as usize;
        assert_eq!(a, b);
    }

    #[test]
    fn parse_json_via_registry() {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        let body = br#"{"code": 200, "data": {"id": 123}}"#;
        let result = ParserRegistry::instance().parse(&headers, body, 200).unwrap();
        assert_eq!(result["code"], 200);
    }

    #[test]
    fn parse_text_via_registry() {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "text/plain".to_string());
        let result = ParserRegistry::instance().parse(&headers, b"Hello World", 200).unwrap();
        assert_eq!(result, serde_json::Value::String("Hello World".to_string()));
    }

    #[test]
    fn parse_html_via_registry_as_text() {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "text/html; charset=utf-8".to_string());
        let result = ParserRegistry::instance().parse(&headers, b"<h1>Hello</h1>", 200).unwrap();
        assert_eq!(result, serde_json::Value::String("<h1>Hello</h1>".to_string()));
    }

    #[test]
    fn parse_gzip_compressed_json_via_registry() {
        let json = "{\"compressed\": true}";
        let compressed = gzip_compress(json.as_bytes());
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        headers.insert("Content-Encoding".to_string(), "gzip".to_string());
        let result = ParserRegistry::instance().parse(&headers, &compressed, 200).unwrap();
        assert_eq!(result["compressed"], true);
    }

    #[test]
    fn parse_empty_json_via_registry_returns_empty_object() {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        let result = ParserRegistry::instance().parse(&headers, &[], 200).unwrap();
        assert!(result.is_object());
        assert!(result.as_object().unwrap().is_empty());
    }

    #[test]
    fn parse_empty_text_via_registry_returns_empty_string() {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "text/plain".to_string());
        let result = ParserRegistry::instance().parse(&headers, &[], 200).unwrap();
        assert_eq!(result, serde_json::Value::String(String::new()));
    }
}