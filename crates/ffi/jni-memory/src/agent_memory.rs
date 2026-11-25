//! 供 Agent 的 JSON 调用边界共用的记忆配置与诊断逻辑。

use std::sync::Arc;

use jni::{sys::jstring, JNIEnv};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::memory::long_term::FastPathConfig;
use openjiuwen_core::memory::long_term::{LongTermMemory, LongTermMemoryBuilder, VariableNames};
use openjiuwen_core::memory::long_term_memory_contract::MemorySearchRequest;
use openjiuwen_core::models::Model;
use openjiuwen_core::store::{Embedding, RuntimePinnedEmbedding};
// 本 crate（memory 专属桥）feature 面恒带 `store-net`（Cargo.toml 五刀写死），
// HTTP embedding 恒可用——主线 `crates/ffi/jni` 侧的 l1/l2/cockipt_device 档位
// 门控在此不复存在。宿主回调 embedding 经 `crate::host_embedding` 解析：Java 侧
// 须用**本 AAR 的** `com.openjiuwen.memory.JniEmbeddingProvider` 注册回调（主线
// AAR 的注册表在另一个 .so 里，互不可见）。
use openjiuwen_core::store::{EmbeddingConfig, OpenAiCompatibleEmbedding};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub(crate) struct MemoryConfig {
    /// `sqlite` 保持原有 JNI 行为；`in_memory` 使用与后端无关的 Rust builder，
    /// 并装配进程内 KV、向量存储及内存 SQLite 消息存储。
    #[serde(default = "default_backend")]
    pub(crate) backend: String,
    #[serde(default)]
    pub(crate) sqlite_path: String,
    /// 缺省时仅持久化变量和消息；标准 L1+ 可配置 HTTP embedding。
    #[serde(default)]
    pub(crate) embedding: Option<EmbeddingSettings>,
    /// 宿主侧 embedding（本 AAR 的 `JniEmbeddingProvider`）；与 HTTP `embedding`
    /// 互斥，回调须在创建引擎前按 provider id 注册完成。
    #[serde(default)]
    pub(crate) host_embedding: Option<HostEmbeddingSettings>,
    /// K-V 规则快链路配置（写入侧规则短路 + 融合词典数据）；缺省不启用。
    #[serde(default)]
    pub(crate) fast_path: Option<FastPathConfig>,
}

fn default_backend() -> String {
    "sqlite".to_string()
}

#[derive(Deserialize)]
pub(crate) struct EmbeddingSettings {
    pub(crate) model_name: String,
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    pub(crate) dimension: i64,
}

#[derive(Deserialize)]
pub(crate) struct HostEmbeddingSettings {
    pub(crate) provider_id: String,
}

impl MemoryConfig {
    /// 是否配置了任一向量后端（HTTP 或宿主回调）。
    pub(crate) fn vector_enabled(&self) -> bool {
        self.embedding.is_some() || self.host_embedding.is_some()
    }

    pub(crate) fn validate(&self) -> Result<(), BaseError> {
        if !matches!(self.backend.as_str(), "sqlite" | "in_memory" | "in-memory") {
            return Err(config_error("memory backend must be sqlite or in_memory"));
        }
        if self.backend == "sqlite" && self.sqlite_path.trim().is_empty() {
            return Err(config_error("memory requires sqlite_path"));
        }
        if self.embedding.is_some() && self.host_embedding.is_some() {
            return Err(config_error(
                "memory cannot configure both embedding and host_embedding",
            ));
        }
        if let Some(embedding) = &self.embedding {
            // 本桥恒带 store-net，HTTP embedding 恒可用（与主线 l1+ 同语义）。
            if embedding.model_name.trim().is_empty()
                || embedding.base_url.trim().is_empty()
                || embedding.dimension <= 0
            {
                return Err(config_error(
                    "memory embedding requires model_name, base_url, positive dimension",
                ));
            }
        }
        if let Some(host) = &self.host_embedding {
            if host.provider_id.trim().is_empty() {
                return Err(config_error(
                    "memory host_embedding requires non-empty provider_id",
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
        // 跨 .so 双 tokio 桥：host 回调与 HTTP embedding 一并钉扎到归属运行时。
        // build 恒在 TOKIO_RUNTIME.block_on 上下文内被调（JNI 创建入口），
        // Handle::try_current 必得本 runtime 句柄；测试路径 tokio::test 同理成立。
        let embedding = match self.resolve_embedding()? {
            Some(embedding) => {
                Some(Arc::new(RuntimePinnedEmbedding::new(embedding)?) as Arc<dyn Embedding>)
            }
            None => None,
        };
        // 引擎级配置目前只承载快链路（不传 = 全默认，行为不变）。
        let engine_config = openjiuwen_core::memory::long_term::MemoryEngineConfig {
            fast_path: self.fast_path,
            ..Default::default()
        };
        let memory = if self.backend == "sqlite" {
            LongTermMemory::with_sqlite_store_with_config(
                &self.sqlite_path,
                extraction_model,
                embedding,
                engine_config,
            )
            .await?
        } else {
            use openjiuwen_core::store::{
                BaseKVStore, InMemoryVectorStore, SimpleMemoryIndex, SqliteDbStore,
            };
            let kv: Arc<dyn BaseKVStore> =
                Arc::new(openjiuwen_core::store::kv::InProcessRedisClient::new());
            let index = Arc::new(SimpleMemoryIndex::new(
                Arc::clone(&kv),
                Arc::new(InMemoryVectorStore::new()),
            ));
            let mut builder: LongTermMemoryBuilder = LongTermMemory::builder()
                .kv_store(kv)
                .memory_index(index)
                .db_store(Arc::new(SqliteDbStore::new()))
                .config(engine_config);
            builder = builder.model(extraction_model);
            if let Some(embedding) = embedding {
                builder = builder.embedding(embedding);
            }
            builder.build().await?
        };
        Ok(Arc::new(memory))
    }

    fn resolve_embedding(&self) -> Result<Option<Arc<dyn Embedding>>, BaseError> {
        if let Some(host) = &self.host_embedding {
            return Ok(Some(crate::host_embedding::resolve(
                host.provider_id.trim(),
            )?));
        }
        if let Some(settings) = &self.embedding {
            let config = EmbeddingConfig {
                model_name: settings.model_name.clone(),
                base_url: settings.base_url.clone(),
                api_key: settings.api_key.clone(),
            };
            return Ok(Some(Arc::new(
                OpenAiCompatibleEmbedding::new(&config).with_dimension(settings.dimension),
            ) as Arc<dyn Embedding>));
        }
        Ok(None)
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

pub(crate) fn config_error(message: impl AsRef<str>) -> BaseError {
    build_error(StatusCode::ConfigError, message.as_ref())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_embedding_is_always_available() {
        // 本桥恒带 store-net：HTTP embedding 的 validate 恒通过
        // （主线 jni crate 的 l1/l2/full 档位门控不适用于本 crate）。
        let config = MemoryConfig {
            backend: "sqlite".to_string(),
            sqlite_path: "memory.sqlite".to_string(),
            embedding: Some(EmbeddingSettings {
                model_name: "embedding-model".to_string(),
                base_url: "https://example.invalid/v1".to_string(),
                api_key: None,
                dimension: 128,
            }),
            host_embedding: None,
            fast_path: None,
        };
        assert!(config.validate().is_ok());
        assert!(config.vector_enabled());
    }

    #[test]
    fn host_embedding_is_accepted_in_the_memory_only_bridge() {
        // 端侧回调经本 crate 的 host_embedding 模块解析（Java 侧须用本 AAR 的
        // JniEmbeddingProvider 注册）；validate 只校验非空 provider_id。
        let config = MemoryConfig {
            backend: "sqlite".to_string(),
            sqlite_path: "memory.sqlite".to_string(),
            embedding: None,
            host_embedding: Some(HostEmbeddingSettings {
                provider_id: "demo-embedding".to_string(),
            }),
            fast_path: None,
        };
        assert!(config.validate().is_ok());
        assert!(config.vector_enabled());
        // 解析发生在 build 期：未注册的 provider id 在此处报 ConfigError。
        let error = match config.resolve_embedding() {
            Err(error) => error,
            Ok(_) => panic!("unregistered provider resolved without a JVM registry"),
        };
        assert!(error.message().contains("not registered"));
    }

    #[test]
    fn host_embedding_with_blank_provider_id_is_rejected() {
        let config = MemoryConfig {
            backend: "sqlite".to_string(),
            sqlite_path: "memory.sqlite".to_string(),
            embedding: None,
            host_embedding: Some(HostEmbeddingSettings {
                provider_id: "   ".to_string(),
            }),
            fast_path: None,
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn host_and_network_embedding_cannot_both_be_set() {
        let config = MemoryConfig {
            backend: "sqlite".to_string(),
            sqlite_path: "memory.sqlite".to_string(),
            embedding: Some(EmbeddingSettings {
                model_name: "embedding-model".to_string(),
                base_url: "https://example.invalid/v1".to_string(),
                api_key: None,
                dimension: 128,
            }),
            host_embedding: Some(HostEmbeddingSettings {
                provider_id: "demo-embedding".to_string(),
            }),
            fast_path: None,
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn backend_validation_allows_sqlite_and_process_local_presets() {
        for backend in ["sqlite", "in_memory", "in-memory"] {
            let config = MemoryConfig {
                backend: backend.to_string(),
                sqlite_path: if backend == "sqlite" {
                    "memory.sqlite".to_string()
                } else {
                    String::new()
                },
                embedding: None,
                host_embedding: None,
                fast_path: None,
            };
            assert!(config.validate().is_ok(), "{backend}");
        }
    }

    #[test]
    fn backend_validation_rejects_unknown_backend_and_missing_sqlite_path() {
        let unknown = MemoryConfig {
            backend: "postgres".to_string(),
            sqlite_path: String::new(),
            embedding: None,
            host_embedding: None,
            fast_path: None,
        };
        assert!(unknown.validate().is_err());

        let missing_path = MemoryConfig {
            backend: "sqlite".to_string(),
            sqlite_path: String::new(),
            embedding: None,
            host_embedding: None,
            fast_path: None,
        };
        assert!(missing_path.validate().is_err());
    }
}
