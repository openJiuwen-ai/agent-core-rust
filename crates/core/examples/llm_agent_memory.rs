//! DeepSeek chat + memory extraction, with an independent embedding service.
//! cargo run -p openjiuwen-core --example llm_agent_memory

#[cfg(all(feature = "llm_agent", feature = "store-sqlite", feature = "store-net"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use openjiuwen_core::{
        agents::{BaseAgent, LLMAgent, LLMAgentConfig},
        memory::long_term::LongTermMemory,
        models::{ModelClientConfig, ModelRequestConfig},
        store::{EmbeddingConfig, OpenAiCompatibleEmbedding},
    };
    use serde_json::json;
    use std::{env, sync::Arc};

    let key = env::var("DEEPSEEK_API_KEY")?;
    let client = ModelClientConfig::new(
        "DeepSeek",
        &key,
        &env::var("DEEPSEEK_API_BASE").unwrap_or_else(|_| "https://api.deepseek.com".into()),
    )
    .with_verify_ssl(true);
    let mut request = ModelRequestConfig::new(
        &env::var("DEEPSEEK_MODEL").unwrap_or_else(|_| "deepseek-chat".into()),
    );
    request.temperature = 0.0;
    let config = LLMAgentConfig {
        id: "llm-memory-demo".into(),
        model_client_config: Some(client),
        model_request_config: Some(request),
        memory_scope_id: "assistant".into(),
        prompt_template: vec![json!({
            "role":"system",
            "content":"根据已知记忆回答用户，记忆为空时不要编造：{{sys_long_term_memory}}"
        })],
        ..LLMAgentConfig::default()
    };

    // DeepSeek is the chat/extraction provider. Vector retrieval requires an
    // embedding endpoint; its provider/model/dimension are configured separately.
    let embedding_config = EmbeddingConfig {
        model_name: env::var("EMBEDDING_MODEL")?,
        base_url: env::var("EMBEDDING_API_BASE")?,
        api_key: env::var("EMBEDDING_API_KEY").ok(),
    };
    let dimension: i64 = env::var("EMBEDDING_DIMENSION")?.parse()?;
    anyhow::ensure!(dimension > 0, "EMBEDDING_DIMENSION must be positive");
    let embedding =
        Arc::new(OpenAiCompatibleEmbedding::new(&embedding_config).with_dimension(dimension));
    let memory = Arc::new(
        LongTermMemory::with_sqlite_store(
            &env::var("LLM_MEMORY_DB").unwrap_or_else(|_| "llm-agent-memory.sqlite".into()),
            config.build_model()?,
            embedding,
        )
        .await?,
    );

    let mut agent = LLMAgent::new(config)?;
    agent.set_memory(memory);
    let first = agent
        .invoke(
            json!({
                "query":"请记住我叫小林，我喜欢不加糖的咖啡。",
                "user_id":"demo-user", "conversation_id":"first-session"
            }),
            None,
        )
        .await?;
    println!("{}", first["output"]);
    // invoke returns before extraction finishes. Await it before testing recall.
    agent.wait_for_memory().await?;
    let second = agent
        .invoke(
            json!({
                "query":"我叫什么名字，我喜欢怎样的咖啡？",
                "user_id":"demo-user", "conversation_id":"second-session"
            }),
            None,
        )
        .await?;
    println!("{}", second["output"]);
    agent.wait_for_memory().await?;
    Ok(())
}

#[cfg(not(all(feature = "llm_agent", feature = "store-sqlite", feature = "store-net")))]
fn main() {
    eprintln!("Enable llm_agent, store-sqlite and store-net features to run this example.");
}
