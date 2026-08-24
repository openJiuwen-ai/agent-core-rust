use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;

fn main() {
    let json = r#"{
      "model_provider": "OpenAI",
      "api_key": "sk-test",
      "api_base": "https://api.deepseek.com",
      "model_name": "deepseek-v4-flash",
      "max_iterations": 50,
      "prompt_template": [
        {
          "content": "test prompt",
          "role": "system"
        }
      ],
      "mem_scope_id": "",
      "model_client_config": {
        "client_id": "sa_java_test",
        "client_provider": "OpenAI",
        "api_key": "sk-test",
        "api_base": "https://api.deepseek.com",
        "verify_ssl": false
      },
      "model_config_obj": {
        "model_name": "deepseek-v4-flash"
      }
    }"#;
    match serde_json::from_str::<ReActAgentConfig>(json) {
        Ok(cfg) => {
            println!("✅ Parsed OK");
            println!("  model_provider: {}", cfg.model_provider);
            println!(
                "  model_client_config is_some: {}",
                cfg.model_client_config.is_some()
            );
            if let Some(mc) = &cfg.model_client_config {
                println!("  client_provider: {}", mc.client_provider);
                println!("  client_id: {}", mc.client_id);
            }
        }
        Err(e) => {
            println!("❌ Parse FAILED: {}", e);
        }
    }
}
