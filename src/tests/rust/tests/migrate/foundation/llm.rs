//! LLM 模块测试迁移。
//!
//! 迁移自 Java：
//! - `llm/output_parsers/JsonOutputParserTest.java` → `JsonOutputParser` + `BaseOutputParser`
//! - `llm/schema/MergeUtilsTest.java` → `merge_parser_content` / `merge_maps`
//! - `llm/ModelClientConfigTest.java` → `ModelClientConfig` + `ProviderType`
//!
//! ## 迁移说明 / 差异
//! - Java 的 `JsonOutputParser.parse/streamParse` 接收 `AssistantMessage` / `String`，
//!   Rust 的 `BaseOutputParser::parse` 接收 `serde_json::Value`（assistant-message 形状的对象
//!   或字符串），语义一致，故测试用 `serde_json` 值驱动。
//! - `ModelClientConfig`：Java builder 在缺少 `apiKey/apiBase/clientProvider` 时抛
//!   `NullPointerException`；Rust 的 `ModelClientConfig::new` 直接接收这三个字符串字段，
//!   不做必填校验（该校验在 `validate_provider` 处体现），故"必填字段校验"类用例跳过。
//! - `ProviderType.fromValue`：Java 有 `fromValue(String)`；Rust 无对等方法，改用
//!   `ProviderType::as_str` + `ModelClientConfig::validate_provider`（大小写不敏感匹配）验证。
//! - 默认 `verify_ssl`：Java 默认 `true`，Rust `ModelClientConfig::new` 默认 `false`，
//!   差异已记录，按 Rust 实际行为断言。

use futures::{Stream, StreamExt};
use std::pin::Pin;

use openjiuwen_core::foundation::llm::json_output_parser::JsonOutputParser;
use openjiuwen_core::foundation::llm::merge_utils::{merge_maps, merge_parser_content};
use openjiuwen_core::foundation::llm::model_request_config::{ModelClientConfig, ProviderType};
use openjiuwen_core::foundation::llm::output_parser::BaseOutputParser;

/// 收集流式解析结果，等价于 Java `collectStreamResults`。
fn collect_stream_results(
    parser: &JsonOutputParser,
    chunks: Vec<serde_json::Value>,
) -> Vec<serde_json::Value> {
    let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
        Box::pin(futures::stream::iter(chunks));
    let mut out = parser.stream_parse(stream);
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let mut results = Vec::new();
        while let Some(item) = out.next().await {
            results.push(item.unwrap());
        }
        results
    })
}

#[cfg(test)]
mod json_output_parser_tests {
    use super::*;

    fn parser() -> JsonOutputParser {
        JsonOutputParser::new()
    }

    #[test]
    fn parse_valid_json_string() {
        let result = parser().parse(&serde_json::json!("{\"name\": \"test\", \"value\": 123}")).unwrap();
        assert_eq!(result, serde_json::json!({"name": "test", "value": 123}));
    }

    #[test]
    fn parse_valid_json_in_markdown() {
        let input = "Here is some info:\n```json\n{\"item\": \"apple\", \"price\": 1.5}\n```\nThanks!";
        let result = parser().parse(&serde_json::Value::String(input.to_string())).unwrap();
        assert_eq!(result, serde_json::json!({"item": "apple", "price": 1.5}));
    }

    #[test]
    fn parse_valid_json_in_assistant_message() {
        // AssistantMessage 形状：对象带 content 字段。
        let input = serde_json::json!({
            "role": "assistant",
            "content": "```json\n{\"status\": \"success\", \"code\": 200}\n```"
        });
        let result = parser().parse(&input).unwrap();
        assert_eq!(result, serde_json::json!({"status": "success", "code": 200}));
    }

    #[test]
    fn parse_invalid_json_string_returns_null() {
        let result = parser().parse(&serde_json::json!("{\"name\": \"test\", \"value\": 123,")).unwrap();
        assert!(result.is_null());
    }

    #[test]
    fn parse_non_json_string_returns_null() {
        let result = parser().parse(&serde_json::json!("This is just plain text.")).unwrap();
        assert!(result.is_null());
    }

    #[test]
    fn parse_empty_string_returns_null() {
        let result = parser().parse(&serde_json::json!("")).unwrap();
        assert!(result.is_null());
    }

    #[test]
    fn parse_null_input_returns_null() {
        let result = parser().parse(&serde_json::Value::Null).unwrap();
        assert!(result.is_null());
    }

    #[test]
    fn parse_complex_json() {
        let complex = r#"
            ```json
            {
                "users": [
                    {"id": 1, "name": "Alice", "active": true},
                    {"id": 2, "name": "Bob", "active": false}
                ],
                "metadata": {"total": 2, "page": 1}
            }
            ```"#;
        let result = parser().parse(&serde_json::Value::String(complex.to_string())).unwrap();
        assert_eq!(result["users"][0]["name"], "Alice");
        assert_eq!(result["users"][0]["active"], true);
        assert_eq!(result["users"][1]["name"], "Bob");
        assert_eq!(result["users"][1]["active"], false);
        assert_eq!(result["metadata"]["total"], 2);
        assert_eq!(result["metadata"]["page"], 1);
    }

    #[test]
    fn stream_parse_valid_json_chunks() {
        let chunks = vec![
            serde_json::json!("```json\n"),
            serde_json::json!("{\"data\": "),
            serde_json::json!("\"value\"}\n"),
            serde_json::json!("```"),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"data": "value"}));
    }

    #[test]
    fn stream_parse_fragmented_json_chunks() {
        let chunks = vec![
            serde_json::json!("Some text before.\n"),
            serde_json::json!("```json\n"),
            serde_json::json!("{\"id\": 1,"),
            serde_json::json!("\"name\": \""),
            serde_json::json!("Fragmented Item\""),
            serde_json::json!("}\n"),
            serde_json::json!("```\n"),
            serde_json::json!("More text after."),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"id": 1, "name": "Fragmented Item"}));
    }

    #[test]
    fn stream_parse_multiple_json_objects() {
        let chunks = vec![
            serde_json::json!("```json\n{\"a\":1}\n```"),
            serde_json::json!("Some text."),
            serde_json::json!("```json\n{\"b\":2}\n```"),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], serde_json::json!({"a": 1}));
        assert_eq!(results[1], serde_json::json!({"b": 2}));
    }

    #[test]
    fn stream_parse_invalid_json_chunks_yields_empty() {
        // 缺少闭合花括号的无效 JSON。
        let chunks = vec![
            serde_json::json!("```json\n"),
            serde_json::json!("{\"data\": "),
            serde_json::json!("\"value\" \n"),
            serde_json::json!("```"),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert!(results.is_empty());
    }

    #[test]
    fn stream_parse_mixed_content_and_json() {
        let chunks = vec![
            serde_json::json!("Hello world. "),
            serde_json::json!("```json\n{\"key\":"),
            serde_json::json!("\"value\"}\n```"),
            serde_json::json!(" End of message."),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"key": "value"}));
    }

    #[test]
    fn stream_parse_assistant_message_chunk_objects() {
        // AssistantMessageChunk 形状：对象带 content 字段。
        let chunks = vec![
            serde_json::json!({"content": "```json\n{\"status\":"}),
            serde_json::json!({"content": "\"ok\"}\n```"}),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"status": "ok"}));
    }

    #[test]
    fn stream_parse_direct_json_without_markdown() {
        let chunks = vec![
            serde_json::json!("{\"direct\":"),
            serde_json::json!("\"json\"}"),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"direct": "json"}));
    }

    #[test]
    fn stream_parse_empty_chunks_yields_empty() {
        let chunks = vec![
            serde_json::json!(""),
            serde_json::json!(""),
            serde_json::json!(""),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert!(results.is_empty());
    }

    #[test]
    fn stream_parse_complex_nested_json_chunks() {
        let chunks = vec![
            serde_json::json!("```json\n{"),
            serde_json::json!("\"users\":["),
            serde_json::json!("{\"id\":1,\"name\":\"Alice\"},"),
            serde_json::json!("{\"id\":2,\"name\":\"Bob\"}"),
            serde_json::json!("],\"total\":2"),
            serde_json::json!("}\n```"),
        ];
        let results = collect_stream_results(&parser(), chunks);
        assert_eq!(results.len(), 1);
        let obj = &results[0];
        assert_eq!(obj["users"][0]["name"], "Alice");
        assert_eq!(obj["users"][1]["name"], "Bob");
        assert_eq!(obj["total"], 2);
    }
}

#[cfg(test)]
mod merge_utils_tests {
    use super::*;

    #[test]
    fn merge_parser_content_null_right_returns_left() {
        assert_eq!(
            merge_parser_content(&serde_json::json!("hello"), &serde_json::Value::Null),
            serde_json::json!("hello")
        );
    }

    #[test]
    fn merge_parser_content_null_left_returns_right() {
        assert_eq!(
            merge_parser_content(&serde_json::Value::Null, &serde_json::json!("world")),
            serde_json::json!("world")
        );
    }

    #[test]
    fn merge_parser_content_both_null_returns_null() {
        assert_eq!(
            merge_parser_content(&serde_json::Value::Null, &serde_json::Value::Null),
            serde_json::Value::Null
        );
    }

    #[test]
    fn merge_parser_content_strings_concat() {
        assert_eq!(
            merge_parser_content(&serde_json::json!("hello "), &serde_json::json!("world")),
            serde_json::json!("hello world")
        );
    }

    #[test]
    fn merge_parser_content_empty_string_concat() {
        assert_eq!(
            merge_parser_content(&serde_json::json!(""), &serde_json::json!("hello")),
            serde_json::json!("hello")
        );
    }

    #[test]
    fn merge_parser_content_lists_concat() {
        assert_eq!(
            merge_parser_content(&serde_json::json!([1, 2, 3]), &serde_json::json!([4, 5])),
            serde_json::json!([1, 2, 3, 4, 5])
        );
    }

    #[test]
    fn merge_parser_content_empty_lists() {
        assert_eq!(
            merge_parser_content(&serde_json::json!([]), &serde_json::json!([])),
            serde_json::json!([])
        );
    }

    #[test]
    fn merge_parser_content_maps_recursive() {
        assert_eq!(
            merge_parser_content(&serde_json::json!({"a": "1", "b": "2"}), &serde_json::json!({"c": "3", "d": "4"})),
            serde_json::json!({"a": "1", "b": "2", "c": "3", "d": "4"})
        );
    }

    #[test]
    fn merge_parser_content_incompatible_types_right_wins() {
        assert_eq!(
            merge_parser_content(&serde_json::json!("string"), &serde_json::json!(42)),
            serde_json::json!(42)
        );
    }

    #[test]
    fn merge_maps_non_overlapping() {
        let left = serde_json::json!({"a": "1"});
        let right = serde_json::json!({"b": "2"});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result, serde_json::json!({"a": "1", "b": "2"}));
    }

    #[test]
    fn merge_maps_overlapping_strings_concat() {
        let left = serde_json::json!({"key": "hello "});
        let right = serde_json::json!({"key": "world"});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result["key"], "hello world");
    }

    #[test]
    fn merge_maps_overlapping_lists_concat() {
        let left = serde_json::json!({"items": ["a", "b"]});
        let right = serde_json::json!({"items": ["c", "d"]});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result["items"], serde_json::json!(["a", "b", "c", "d"]));
    }

    #[test]
    fn merge_maps_overlapping_nested_maps_recursive() {
        let left = serde_json::json!({"nested": {"x": "1"}});
        let right = serde_json::json!({"nested": {"y": "2"}});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result["nested"]["x"], "1");
        assert_eq!(result["nested"]["y"], "2");
    }

    #[test]
    fn merge_maps_overlapping_incompatible_types_right_wins() {
        let left = serde_json::json!({"key": "string"});
        let right = serde_json::json!({"key": 42});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result["key"], 42);
    }

    #[test]
    fn merge_maps_does_not_modify_originals() {
        let left = serde_json::json!({"a": "1"});
        let right = serde_json::json!({"b": "2"});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result.as_object().unwrap().len(), 2);
        assert_eq!(left.as_object().unwrap().len(), 1);
        assert_eq!(right.as_object().unwrap().len(), 1);
    }

    #[test]
    fn merge_maps_with_empty_maps() {
        let left = serde_json::json!({"a": "1"});
        let empty = serde_json::json!({});
        assert_eq!(
            merge_maps(left.as_object().unwrap(), empty.as_object().unwrap()),
            serde_json::json!({"a": "1"})
        );
        assert_eq!(
            merge_maps(empty.as_object().unwrap(), left.as_object().unwrap()),
            serde_json::json!({"a": "1"})
        );
    }

    #[test]
    fn merge_maps_deep_recursive() {
        let left = serde_json::json!({"level1": {"level2": {"content": "hello "}}});
        let right = serde_json::json!({"level1": {"level2": {"content": "world"}}});
        let result = merge_maps(left.as_object().unwrap(), right.as_object().unwrap());
        assert_eq!(result["level1"]["level2"]["content"], "hello world");
    }
}

#[cfg(test)]
mod model_config_tests {
    use super::*;

    #[test]
    fn provider_type_as_str_roundtrip() {
        assert_eq!(ProviderType::OpenAI.as_str(), "OpenAI");
        assert_eq!(ProviderType::SiliconFlow.as_str(), "SiliconFlow");
        assert_eq!(ProviderType::DashScope.as_str(), "DashScope");
    }

    #[test]
    fn validate_provider_supported_case_insensitive() {
        let cfg = ModelClientConfig::new("OpenAI", "key", "base");
        assert_eq!(cfg.validate_provider().unwrap(), ProviderType::OpenAI);
        let cfg2 = ModelClientConfig::new("openai", "key", "base");
        assert_eq!(cfg2.validate_provider().unwrap(), ProviderType::OpenAI);
        assert_eq!(ModelClientConfig::new("siliconflow", "k", "b").validate_provider().unwrap(), ProviderType::SiliconFlow);
    }

    #[test]
    fn validate_provider_invalid_errors() {
        let cfg = ModelClientConfig::new("mock-LLM", "key", "base");
        assert!(cfg.validate_provider().is_err());
    }

    #[test]
    fn config_accepts_supported_provider_string() {
        let cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        assert_eq!(cfg.client_provider, "OpenAI");
        let cfg2 = ModelClientConfig::new("SiliconFlow", "sk-test", "http://localhost");
        assert_eq!(cfg2.client_provider, "SiliconFlow");
    }

    #[test]
    fn config_default_timeout() {
        let cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        assert_eq!(cfg.timeout, 60.0);
    }

    #[test]
    fn config_custom_timeout() {
        let mut cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        cfg.timeout = 120.0;
        assert_eq!(cfg.timeout, 120.0);
    }

    #[test]
    fn config_auto_generates_client_id() {
        let cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        assert!(!cfg.client_id.is_empty());
    }

    #[test]
    fn config_custom_client_id() {
        let mut cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        cfg.client_id = "my-custom-id".to_string();
        assert_eq!(cfg.client_id, "my-custom-id");
    }

    #[test]
    fn config_default_max_retries() {
        let cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        assert_eq!(cfg.max_retries, 3);
    }

    #[test]
    fn config_verify_ssl_settable() {
        // Java 默认 verifySsl=true；Rust new() 默认 false，用 with_verify_ssl 显式开启。
        let cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost")
            .with_verify_ssl(true);
        assert!(cfg.verify_ssl);
    }

    #[test]
    fn config_extra_fields() {
        let mut cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost");
        cfg.extra_fields = Some(serde_json::json!({"custom_param": "custom_value"}));
        assert_eq!(cfg.extra_fields.as_ref().unwrap()["custom_param"], "custom_value");
    }

    #[test]
    fn config_custom_headers() {
        // 生码演进适配：ModelClientConfig 的 custom_headers / with_custom_headers 已
        // 重命名为 headers / with_headers（1566c65 统一 wire 契约为 snake_case，
        // 见 crates/openjiuwen-core/src/foundation/llm/model_request_config.rs）。
        let headers = serde_json::json!({"X-Test": "1", "X-Trace": "demo"});
        let cfg = ModelClientConfig::new("OpenAI", "sk-test", "http://localhost")
            .with_headers(headers);
        let map = cfg.headers.as_ref().unwrap().as_object().unwrap();
        assert_eq!(map["X-Test"], "1");
        assert_eq!(map["X-Trace"], "demo");
    }

    #[test]
    fn config_allows_registered_string_provider() {
        // client_provider 只是 String，构造时不校验注册表（与 Java 一致）。
        let cfg = ModelClientConfig::new("TempMockLLM", "sk-test", "http://localhost");
        assert_eq!(cfg.client_provider, "TempMockLLM");
    }
}