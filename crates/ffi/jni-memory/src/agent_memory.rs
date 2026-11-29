//! 供 Agent 的 JSON 调用边界共用的记忆配置与诊断逻辑。

use std::sync::Arc;

use jni::{sys::jstring, JNIEnv};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::memory::long_term::fastpath::KvDictionary;
use openjiuwen_core::memory::long_term::FastPathConfig;
use openjiuwen_core::memory::long_term::{LongTermMemory, LongTermMemoryBuilder, VariableNames};
use openjiuwen_core::memory::long_term_memory_contract::MemorySearchRequest;
use openjiuwen_core::models::Model;
use openjiuwen_core::store::{Embedding, RuntimePinnedEmbedding};
// 本 crate（memory 专属桥）feature 面为两刀（memory-longterm + models-custom，
// 2026-11-26 商用窄面）：**不含 store-net**——HTTP `embedding` 配置被拒绝，
// 向量一律走宿主回调（`crate::host_embedding`，Java 侧须用**本 AAR 的**
// `com.openjiuwen.memory.JniEmbeddingProvider` 注册；主线 AAR 的注册表在
// 另一个 .so 里，互不可见）。
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub(crate) struct MemoryConfig {
    /// `in_memory` 为本 AAR 唯一可用后端（进程内 KV + 向量 + 消息存储）；
    /// `sqlite` 需 `store-sqlite`（已出面），配置将被明确拒绝——宿主存储
    /// 请走 `createWithStorage` 的 adapter 模式。
    #[serde(default = "default_backend")]
    pub(crate) backend: String,
    /// 仅供 `sqlite` 后端使用；本 AAR 不编译该后端，字段保留仅为给出
    /// 明确的拒绝信息。
    #[serde(default)]
    pub(crate) sqlite_path: String,
    /// **不可用**（需 store-net，已出面）：配置将被拒绝。保留字段仅为
    /// serde 兼容与明确报错；标准做法是 host_embedding 回调。
    #[serde(default)]
    pub(crate) embedding: Option<EmbeddingSettings>,
    /// 宿主侧 embedding（本 AAR 的 `JniEmbeddingProvider`）；唯一的向量
    /// 通道，回调须在创建引擎前按 provider id 注册完成。
    #[serde(default)]
    pub(crate) host_embedding: Option<HostEmbeddingSettings>,
    /// K-V 规则快链路配置（写入侧规则短路 + 融合词典数据）；缺省不启用。
    ///
    /// `dictionary` 子树不在此处反序列化：由调用方经
    /// [`extract_fast_path_dictionary`] 从整包 Value 树摘出后，
    /// 与本结构一起交给 [`build_fast_path`] 组装——避开 serde 通道对
    /// 词典的二次树重建（构造期 native 堆瞬态峰值的主要来源）。
    #[serde(default)]
    pub(crate) fast_path: Option<FastPathOptions>,
}

/// `fast_path` 段的桥侧解析形态（不含词典）。
///
/// 字段与 core [`FastPathConfig`] 一一对应；`dictionary` 由
/// [`build_fast_path`] 单独装配。serde 语义与原先直接反序列化
/// `FastPathConfig` 保持一致：字段缺省取默认值，未知字段忽略。
#[derive(Deserialize, Default)]
pub(crate) struct FastPathOptions {
    #[serde(default)]
    pub(crate) directive_gated: bool,
    #[serde(default)]
    pub(crate) kv_write_fast_path: bool,
    #[serde(default)]
    pub(crate) memory_directives: Option<Vec<String>>,
}

/// 从整包配置 Value 树中摘出 `fast_path.dictionary` 子树（owned move，零拷贝）。
///
/// `null` 与缺省同样视为「未提供」（对齐 serde `Option` 的语义）；
/// `fast_path` 段缺失或非对象时返回 `None`（段本身的类型错误由
/// 整包反序列化路径报出）。
pub(crate) fn extract_fast_path_dictionary(root: &mut Value) -> Option<Value> {
    root.get_mut("fast_path")?
        .as_object_mut()?
        .remove("dictionary")
        .filter(|dictionary| !dictionary.is_null())
}

/// 把桥侧 `fast_path` 选项与摘出的词典子树组装为 core 的 [`FastPathConfig`]。
///
/// 词典经 [`KvDictionary::from_value`] 引用遍历直接构建（单次解析），
/// 解析失败返回词典级错误（`MEMORY_SET_CONFIG_EXECUTION_ERROR`）。
/// 两者皆缺省时不装配快链路。
///
/// # Errors
/// 词典子树不符合 schema 时返回 `KvDictionary::from_value` 的错误。
pub(crate) fn build_fast_path(
    options: Option<FastPathOptions>,
    dictionary: Option<Value>,
) -> Result<Option<FastPathConfig>, BaseError> {
    let Some(options) = options else {
        return Ok(None);
    };
    let dictionary = match dictionary {
        Some(value) => Some(KvDictionary::from_value(&value)?),
        None => None,
    };
    Ok(Some(FastPathConfig {
        directive_gated: options.directive_gated,
        kv_write_fast_path: options.kv_write_fast_path,
        memory_directives: options.memory_directives,
        dictionary,
    }))
}

fn default_backend() -> String {
    "in_memory".to_string()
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
            return Err(config_error("memory backend must be in_memory"));
        }
        if self.backend == "sqlite" {
            // store-sqlite 已随商用窄面出图：宿主存储走 adapter 模式。
            return Err(config_error(
                "sqlite backend (store-sqlite) is not compiled into this AAR; \
                 use builder().storage(adapter, options) host-storage mode",
            ));
        }
        if self.embedding.is_some() {
            // store-net 已出面：向量一律走宿主回调。
            return Err(config_error(
                "HTTP embedding (store-net) is not compiled into this AAR; \
                 use host_embedding via JniEmbeddingProvider",
            ));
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
        fast_path_dictionary: Option<Value>,
    ) -> Result<Arc<LongTermMemory>, BaseError> {
        self.validate()?;
        // 跨 .so 双 tokio 桥：host 回调钉扎到归属运行时。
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
            fast_path: build_fast_path(self.fast_path, fast_path_dictionary)?,
            ..Default::default()
        };
        // validate 已排除 sqlite/HTTP embedding：唯一后端为 in_memory——
        // 进程内 KV + 向量索引 + 进程内消息存储（原内存 SQLite 的等位替身，
        // 进程生命周期语义一致且保留消息全字段）。
        use openjiuwen_core::store::{
            BaseKVStore, InMemoryMessageStore, InMemoryVectorStore, SimpleMemoryIndex,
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
            .message_store(Arc::new(InMemoryMessageStore::new()))
            .config(engine_config);
        builder = builder.model(extraction_model);
        if let Some(embedding) = embedding {
            builder = builder.embedding(embedding);
        }
        let memory = builder.build().await?;
        Ok(Arc::new(memory))
    }

    fn resolve_embedding(&self) -> Result<Option<Arc<dyn Embedding>>, BaseError> {
        if let Some(host) = &self.host_embedding {
            return Ok(Some(crate::host_embedding::resolve(
                host.provider_id.trim(),
            )?));
        }
        // HTTP embedding 已被 validate 拒绝，此处不存在其他通道。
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
    fn extract_moves_the_dictionary_subtree_without_touching_the_rest() {
        // 词典子树经 owned move 摘出：整包树上不再残留词典数据，
        // 摘出结果可直接走 KvDictionary::from_value 单次解析。
        let mut root: Value = serde_json::from_str(
            r#"{"backend":"in_memory","fast_path":{"kv_write_fast_path":true,
                "dictionary":{"dictionary":[{"key":"氛围灯颜色","type":"enum","values":["红"]}]}}}"#,
        )
        .expect("parse root");
        let dictionary = extract_fast_path_dictionary(&mut root).expect("dictionary subtree");
        assert!(root
            .get("fast_path")
            .and_then(|fast_path| fast_path.get("dictionary"))
            .is_none());
        let built = build_fast_path(
            Some(FastPathOptions {
                kv_write_fast_path: true,
                ..Default::default()
            }),
            Some(dictionary),
        )
        .expect("build fast path")
        .expect("fast path configured");
        let dictionary = built.dictionary.expect("dictionary assembled");
        assert!(dictionary.by_key("氛围灯颜色").is_some());
    }

    #[test]
    fn null_missing_or_malformed_fast_path_dictionary_is_treated_as_absent() {
        // null / dictionary 缺失 / fast_path 段缺失：均视为「未提供」，
        // 对齐原先 serde Option 的语义。
        let mut root: Value = serde_json::from_str(r#"{"fast_path":{"dictionary":null}}"#)
            .expect("parse null dictionary");
        assert!(extract_fast_path_dictionary(&mut root).is_none());

        let mut root: Value =
            serde_json::from_str(r#"{"fast_path":{"kv_write_fast_path":true}}"#).expect("parse");
        assert!(extract_fast_path_dictionary(&mut root).is_none());

        let mut root: Value = serde_json::json!({});
        assert!(extract_fast_path_dictionary(&mut root).is_none());

        // fast_path 非对象：摘取同样视为未提供（段的类型错误由整包
        // 反序列化路径报出，与原先语义一致）。
        let mut root: Value = serde_json::from_str(r#"{"fast_path":true}"#).expect("parse");
        assert!(extract_fast_path_dictionary(&mut root).is_none());
    }

    #[test]
    fn build_without_options_disables_the_fast_path() {
        assert!(build_fast_path(None, None).expect("build").is_none());
    }

    #[test]
    fn invalid_dictionary_reports_the_dictionary_error() {
        // 词典 schema 错误直接以词典级错误（158001）暴露，而非笼统的
        // 「Invalid memory configuration fields」。
        let error = build_fast_path(
            Some(FastPathOptions::default()),
            Some(serde_json::json!({"dictionary":[]})),
        )
        .expect_err("empty dictionary rejected");
        assert_eq!(error.code(), 158001);
    }

    #[test]
    fn http_embedding_is_rejected() {
        // 本桥不含 store-net：HTTP embedding 在 validate 即被拒绝
        //（信息指明改用 host_embedding 回调）。
        let config = MemoryConfig {
            backend: "in_memory".to_string(),
            sqlite_path: String::new(),
            embedding: Some(EmbeddingSettings {
                model_name: "embedding-model".to_string(),
                base_url: "https://example.invalid/v1".to_string(),
                api_key: None,
                dimension: 128,
            }),
            host_embedding: None,
            fast_path: None,
        };
        let error = config.validate().err().expect("HTTP embedding rejected");
        assert!(error.message().contains("host_embedding"));
    }

    #[test]
    fn sqlite_backend_is_rejected() {
        // store-sqlite 已随商用窄面出图：sqlite 后端被拒绝（信息指明
        // storage(adapter) 宿主存储模式）。
        let config = MemoryConfig {
            backend: "sqlite".to_string(),
            sqlite_path: "memory.sqlite".to_string(),
            embedding: None,
            host_embedding: None,
            fast_path: None,
        };
        let error = config.validate().err().expect("sqlite backend rejected");
        assert!(error.message().contains("host-storage"));
    }

    #[test]
    fn host_embedding_is_accepted_in_the_memory_only_bridge() {
        // 端侧回调经本 crate 的 host_embedding 模块解析（Java 侧须用本 AAR 的
        // JniEmbeddingProvider 注册）；validate 只校验非空 provider_id。
        let config = MemoryConfig {
            backend: "in_memory".to_string(),
            sqlite_path: String::new(),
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
            backend: "in_memory".to_string(),
            sqlite_path: String::new(),
            embedding: None,
            host_embedding: Some(HostEmbeddingSettings {
                provider_id: "   ".to_string(),
            }),
            fast_path: None,
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn backend_validation_allows_process_local_presets_only() {
        for backend in ["in_memory", "in-memory"] {
            let config = MemoryConfig {
                backend: backend.to_string(),
                sqlite_path: String::new(),
                embedding: None,
                host_embedding: None,
                fast_path: None,
            };
            assert!(config.validate().is_ok(), "{backend}");
        }
    }

    #[test]
    fn backend_validation_rejects_unknown_backend() {
        let unknown = MemoryConfig {
            backend: "postgres".to_string(),
            sqlite_path: String::new(),
            embedding: None,
            host_embedding: None,
            fast_path: None,
        };
        assert!(unknown.validate().is_err());
    }
}
