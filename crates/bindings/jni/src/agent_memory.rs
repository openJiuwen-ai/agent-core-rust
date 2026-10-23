//! Shared memory configuration and diagnostics for the JSON agent boundaries.

use std::sync::Arc;

use jni::{sys::jstring, JNIEnv};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::memory::long_term::{LongTermMemory, VariableNames};
use openjiuwen_core::memory::long_term_memory_contract::MemorySearchRequest;
use openjiuwen_core::models::Model;
use openjiuwen_core::store::{EmbeddingConfig, OpenAiCompatibleEmbedding};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MemoryAssembly {
    #[default]
    Direct,
    Rail,
}

impl MemoryAssembly {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Rail => "rail",
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct MemoryConfig {
    pub(crate) sqlite_path: String,
    #[serde(default)]
    pub(crate) assembly_mode: MemoryAssembly,
    /// 缺省时仅持久化变量和消息，不创建 embedding 客户端。
    #[serde(default)]
    pub(crate) embedding: Option<EmbeddingSettings>,
}

#[derive(Deserialize)]
pub(crate) struct EmbeddingSettings {
    model_name: String,
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    dimension: i64,
}

impl MemoryConfig {
    pub(crate) fn validate(&self) -> Result<(), BaseError> {
        if self.sqlite_path.trim().is_empty() {
            return Err(config_error("memory requires sqlite_path"));
        }
        if let Some(embedding) = &self.embedding {
            if embedding.model_name.trim().is_empty()
                || embedding.base_url.trim().is_empty()
                || embedding.dimension <= 0
            {
                return Err(config_error(
                    "memory embedding requires model_name, base_url, positive dimension",
                ));
            }
        }
        Ok(())
    }

    pub(crate) async fn build(
        self,
        extraction_model: Model,
    ) -> Result<Arc<LongTermMemory>, BaseError> {
        self.validate()?;
        let memory = match self.embedding {
            Some(settings) => {
                let config = EmbeddingConfig {
                    model_name: settings.model_name,
                    base_url: settings.base_url,
                    api_key: settings.api_key,
                };
                let embedding = Arc::new(
                    OpenAiCompatibleEmbedding::new(&config).with_dimension(settings.dimension),
                );
                LongTermMemory::with_sqlite_store(&self.sqlite_path, extraction_model, embedding)
                    .await?
            }
            None => {
                LongTermMemory::with_sqlite_store_without_embedding(
                    &self.sqlite_path,
                    extraction_model,
                )
                .await?
            }
        };
        Ok(Arc::new(memory))
    }
}

pub(crate) async fn search_memory(
    memory: &LongTermMemory,
    vector_memory_enabled: bool,
    query: &str,
    user: &str,
    scope: &str,
    limit: i32,
) -> Result<Value, BaseError> {
    if user.trim().is_empty() || scope.trim().is_empty() || !(1..=1000).contains(&limit) {
        return Err(config_error(
            "Memory search requires user_id, scope_id, and limit in 1..1000",
        ));
    }
    let variables = memory
        .get_variables(VariableNames::All, user, scope)
        .await?;
    let total = memory.user_mem_total_num(user, scope).await?;
    let memories = if query.trim().is_empty() || !vector_memory_enabled {
        Vec::new()
    } else {
        memory
            .search_user_mem(MemorySearchRequest {
                query,
                num: i64::from(limit),
                user_id: user,
                scope_id: scope,
                threshold: 0.0,
            })
            .await?
    };
    Ok(
        json!({"memories":memories, "variables":variables, "total":total,
        "vector_index_persistence":"process", "vector_index_lifetime":"memory_engine"}),
    )
}

pub(crate) fn config_error(message: &str) -> BaseError {
    build_error(StatusCode::ConfigError, message)
}

pub(crate) fn response(
    env: &mut JNIEnv,
    result: Result<Value, BaseError>,
    secrets: &[String],
) -> jstring {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return crate::helpers::jni_error_json(env, "Agent JNI argument conversion failed", 120100);
    }
    let value = result.unwrap_or_else(|error| {
        json!({"code":error.code(), "status":error.status().name(),
            "message":redact(error.message(), secrets), "result_type":"error"})
    });
    crate::helpers::new_jstring(env, &value.to_string())
}

pub(crate) fn redact(message: &str, secrets: &[String]) -> String {
    let mut result = message.to_owned();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        result = result.replace(secret, "[REDACTED]");
    }
    result
}

pub(crate) fn collect_secrets(value: &Value, secrets: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if ["api_key", "apiKey", "authorization", "Authorization"].contains(&key.as_str()) {
                    if let Some(secret) = value.as_str().filter(|secret| !secret.is_empty()) {
                        if !secrets.iter().any(|known| known == secret) {
                            secrets.push(secret.to_owned());
                        }
                    }
                } else {
                    collect_secrets(value, secrets);
                }
            }
        }
        Value::Array(values) => values
            .iter()
            .for_each(|value| collect_secrets(value, secrets)),
        _ => {}
    }
}
