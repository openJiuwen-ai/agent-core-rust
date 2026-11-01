//! 迁移自 Java `singleagent/agents/ReActAgentConfigTest.java`。
//!
//! 行为差异：
//! - Java `testConfigureCustomHeadersBeforeModelClient` 会把这些 header 传播到
//!   `modelClientConfig.headers`；Rust 的 `configure_model_client` 不读取
//!   `custom_headers`，因此只验证各自字段被设置。
//! - `configure_context_processors`：Java 用 `List<String>`，Rust 用
//!   `Vec<ProcessorSpec>`。

use openjiuwen_core::agents::ReActAgentConfig;
use openjiuwen_core::context::ProcessorSpec;

#[test]
fn default_values() {
    // Java `testDefaultValues`。
    let config = ReActAgentConfig::new();
    assert_eq!(config.model_name, "");
    assert_eq!(config.model_provider, "openai");
    assert_eq!(config.api_key, "");
    assert_eq!(config.api_base, "");
    assert_eq!(config.prompt_template_name, "");
    assert!(config.prompt_template.is_empty());
    assert!(config.custom_headers.is_none());
    assert_eq!(config.max_iterations, 5);
    assert!(config.model_client_config.is_none());
    assert!(config.model_config_obj.is_none());
    assert!(config.sys_operation_id.is_none());
}

#[test]
fn configure_model() {
    // Java `testConfigureModel`。
    let mut config = ReActAgentConfig::new();
    config.configure_model("gpt-4");
    assert_eq!(config.model_name, "gpt-4");
}

#[test]
fn configure_model_provider() {
    // Java `testConfigureModelProvider`。
    let mut config = ReActAgentConfig::new();
    config.configure_model_provider("azure", "key123", "https://api.example.com");
    assert_eq!(config.model_provider, "azure");
    assert_eq!(config.api_key, "key123");
    assert_eq!(config.api_base, "https://api.example.com");
}

#[test]
fn configure_prompt() {
    // Java `testConfigurePrompt`。
    let mut config = ReActAgentConfig::new();
    config.configure_prompt("my_prompt");
    assert_eq!(config.prompt_template_name, "my_prompt");
}

#[test]
fn configure_prompt_template() {
    // Java `testConfigurePromptTemplate`。
    let mut config = ReActAgentConfig::new();
    config.configure_prompt_template(vec![
        serde_json::json!({"role": "system", "content": "You are a helper"}),
    ]);
    assert_eq!(config.prompt_template.len(), 1);
    assert_eq!(config.prompt_template[0]["role"], "system");
}

#[test]
fn configure_context_engine() {
    // Java `testConfigureContextEngine`。
    let mut config = ReActAgentConfig::new();
    config.configure_context_engine(Some(100), Some(5), true);
    assert_eq!(config.context_engine_config.max_context_message_num, 100);
    assert_eq!(
        config.context_engine_config.default_window_round_num,
        Some(5)
    );
    assert!(config.context_engine_config.enable_reload);
}

#[test]
fn legacy_memory_scope_is_ignored_by_agent_config() {
    let config: ReActAgentConfig = serde_json::from_value(serde_json::json!({
        "model_name": "gpt-4o",
        "mem_scope_id": "scope-1"
    }))
    .unwrap();
    assert_eq!(config.model_name, "gpt-4o");
    let serialized = serde_json::to_value(config).unwrap();
    assert!(serialized.get("mem_scope_id").is_none());
}

#[test]
fn configure_max_iterations() {
    // Java `testConfigureMaxIterations`。
    let mut config = ReActAgentConfig::new();
    config.configure_max_iterations(10);
    assert_eq!(config.max_iterations, 10);
}

#[test]
fn configure_model_client() {
    // Java `testConfigureModelClient`。
    let mut config = ReActAgentConfig::new();
    config.configure_model_client("openai", "key", "https://api.openai.com", "gpt-4", false);
    assert_eq!(config.model_provider, "openai");
    assert_eq!(config.api_key, "key");
    assert_eq!(config.api_base, "https://api.openai.com");
    assert_eq!(config.model_name, "gpt-4");
    assert!(config.model_client_config.is_some());
    assert!(config.model_config_obj.is_some());
    assert_eq!(config.model_config_obj.unwrap().model_name, "gpt-4");
}

#[test]
fn configure_model_client_updates_existing_model_config() {
    // Java `testConfigureModelClientUpdatesExistingModelConfig`。
    let mut config = ReActAgentConfig::new();
    config.model_config_obj = Some(openjiuwen_core::models::ModelRequestConfig::new(
        "old-model",
    ));
    config.configure_model_client("openai", "key", "url", "new-model", true);
    let mc = config
        .model_config_obj
        .as_ref()
        .expect("model config present");
    assert_eq!(mc.model_name, "new-model");
}

#[test]
fn configure_context_processors() {
    // Java `testConfigureContextProcessors`。
    let mut config = ReActAgentConfig::new();
    config.configure_context_processors(vec![
        ProcessorSpec::new("proc1", serde_json::json!({})),
        ProcessorSpec::new("proc2", serde_json::json!({})),
    ]);
    assert_eq!(config.context_processors.len(), 2);
}

#[test]
fn configure_custom_headers() {
    // Java `testConfigureCustomHeadersBeforeModelClient`（Rust 只存 custom_headers，
    // 不传播到 model client）。
    let mut config = ReActAgentConfig::new();
    config
        .configure_custom_headers(serde_json::json!({"token": "token-123", "userId": "user-456"}));
    assert_eq!(
        config.custom_headers.as_ref().unwrap()["token"],
        "token-123"
    );
    assert_eq!(
        config.custom_headers.as_ref().unwrap()["userId"],
        "user-456"
    );
}

#[test]
fn builder_full_config_fields() {
    // Java `testBuilderFullConfig`。
    let mut config = ReActAgentConfig::new();
    config.configure_model("gpt-4");
    config.model_provider = "openai".to_string();
    config.api_key = "key".to_string();
    config.api_base = "url".to_string();
    config.configure_max_iterations(8);
    config.configure_prompt_template(vec![
        serde_json::json!({"role": "system", "content": "hello"}),
    ]);
    assert_eq!(config.model_name, "gpt-4");
    assert_eq!(config.max_iterations, 8);
}

#[test]
fn chaining_returns_self() {
    // Java `testChainingReturnsSelf`：`&mut Self` 链式调用。
    let mut config = ReActAgentConfig::new();
    config.configure_model("x").configure_max_iterations(3);
    assert_eq!(config.model_name, "x");
    assert_eq!(config.max_iterations, 3);
}

#[test]
fn partial_json_deserializes_with_defaults() {
    // Rust 特有：部分 JSON 反序列化时其余字段回退默认值。
    let json = serde_json::json!({"model_name": "gpt-4o"});
    let c: ReActAgentConfig = serde_json::from_value(json).unwrap();
    assert_eq!(c.model_name, "gpt-4o");
    assert_eq!(c.model_provider, "openai");
    assert_eq!(c.max_iterations, 5);
}
