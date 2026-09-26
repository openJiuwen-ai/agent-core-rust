//! tool 模块测试迁移。
//!
//! 迁移自 Java：
//! - `tool/ToolCardTest.java` → `ToolCard` + `ToolInfo`
//! - `tool/function/LocalFunctionTest.java` → `LocalFunction` (impl `Tool`)
//! - `tool/mcp/McpToolTest.java` → `McpTool` / `McpToolCard` / `McpServerConfig` / `McpClient`
//!
//! ## 迁移说明 / 差异
//! - `ToolCard`/`McpToolCard`/`McpServerConfig` 在 Rust 无 Java 式 builder，用结构体字面量 /
//!   `new(..)` 构造。
//! - Java 子类通过 `map` / `List` 动态返回；Rust 统一用 `serde_json::Value`。
//! - `LocalFunction`/`McpTool` 的 `invoke` 是异步的（`#[tokio::test]` + `.await`）。
//! - `McpServerConfig` 默认 `client_type`：Java 为 `"sse"`，Rust 为 `"stdio"`（serde 默认）。
//!   已按 Rust 实际默认值断言并记录。
//! - `LocalFunction` Java 的 `getFunc`/`null` 校验用例跳过（Rust 无对应暴露）。
//! - 原 `ApiParamMapperTest` / `RestfulApiTest` / `ResponseParserTest`（service_api 子树）
//!   于 2026-09-25 随 service_api 收缩为 crate 私有而移除（service_api 不对外暴露，
//!   crate 内部单测保留覆盖）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use openjiuwen_core::common::exception::{BaseError, StatusCode};
use openjiuwen_core::common::schema::BaseCard;
use openjiuwen_core::tools::LocalFunction;
use openjiuwen_core::tools::{McpClient, McpServerConfig, McpTool, McpToolCard, McpToolResult, NO_TIMEOUT};
use openjiuwen_core::tools::{Tool, ToolCard};
use openjiuwen_core::tools::{McpToolInfo, ToolInfo};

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

// ============================== ApiParamMapper / RestfulApi / ResponseParser ==============================
// 原 `api_param_mapper_tests` / `restful_api_tests` / `response_parser_tests` 三个模块
// （迁移自 Java `ApiParamMapperTest` / `RestfulApiTest` / `ResponseParserTest`）已随
// service_api 子树收缩为 crate 私有而整体移除（2026-09-25，方案见 docs §12）；
// 对应行为由 crates/openjiuwen-core/src/foundation/tool/service_api/ 内部单测覆盖。