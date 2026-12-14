//! JNI 宿主 embedding 回调桥接（memory 专属 AAR 版）。
//!
//! Java 通过 `com.openjiuwen.memory.JniEmbeddingProvider.register` 向**本库**
//! 注册进程级回调；长期记忆在 `host_embedding.provider_id`（默认后端与
//! 宿主存储模式共用同一张注册表）处解析为 `Arc<dyn Embedding>`，端侧
//! ONNX / 自管 HTTP 等向量化能力由此注入，无需真实 embedding 服务。
//!
//! 与主线 `crates/ffi/jni/src/jni_embedding_provider.rs` 同一模式、独立实现：
//! 两个 cdylib 的注册表互不可见（`libjiuwen_memory_jni.so` 与主线
//! `libjiuwenrust_jni.so` 可同 App 共存），宿主须用**对应 AAR 的**
//! `JniEmbeddingProvider` 注册，引擎才能在本库内解析到回调。

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::store::Embedding;
use serde::Deserialize;
use serde_json::{json, Value};

const CLASS_PATH: &str = "com/openjiuwen/memory/JniEmbeddingProvider";
const ON_EMBED_SIG: &str = "(Ljava/lang/String;)Ljava/lang/String;";

/// 注册被拒绝：空 id、非法维度、空回调、`GlobalRef` 失败或重复 id。
const REGISTER_REJECTED: jboolean = JNI_FALSE;

struct RegisteredEmbedding {
    dimension: i64,
    callback: Arc<GlobalRef>,
}

fn registry() -> &'static Mutex<HashMap<String, RegisteredEmbedding>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, RegisteredEmbedding>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 由 Java `HostEmbeddingCall` 驱动的 `Embedding` 实现。
struct JniHostEmbedding {
    provider_id: String,
    dimension: i64,
    callback: Arc<GlobalRef>,
}

#[async_trait::async_trait]
impl Embedding for JniHostEmbedding {
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
        let mut rows = self.embed_texts("query", &[text.to_owned()], None).await?;
        rows.pop()
            .ok_or_else(|| embedding_error("host embedding returned no vector for a single query"))
    }

    async fn embed_documents(
        &self,
        texts: &[String],
        batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        self.embed_texts("documents", texts, batch_size).await
    }

    fn dimension(&self) -> i64 {
        self.dimension
    }
}

impl JniHostEmbedding {
    async fn embed_texts(
        &self,
        kind: &str,
        texts: &[String],
        batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let request = json!({
            "texts": texts,
            "batch_size": batch_size,
            "provider_id": self.provider_id,
            "dimension": self.dimension,
        })
        .to_string();
        crate::diagnostics::info("embedding.input", || format!("kind={kind} {request}"));
        let callback = Arc::clone(&self.callback);
        let expected = texts.len();
        let dimension = self.dimension;
        let provider_id = self.provider_id.clone();
        // 宿主回调可能同步阻塞（端侧推理或自管 HTTP），不能占着 async worker。
        let result =
            tokio::task::spawn_blocking(move || host_embed_call(callback.as_ref(), &request))
                .await
                .map_err(|error| {
                    embedding_error(format!(
                        "host embedding join failed for {provider_id}: {error}"
                    ))
                })
                .and_then(std::convert::identity)
                .and_then(|reply| parse_host_embeddings(&reply, expected, dimension));
        crate::diagnostics::info("embedding.output", || match &result {
            Ok(vectors) => format!(
                "kind={kind} provider_id={provider_id} vectors={} dimension={dimension}",
                vectors.len()
            ),
            Err(_) => format!("kind={kind} provider_id={provider_id} status=error"),
        });
        result
    }
}

/// 按 provider id 解析已注册的宿主 embedding。
pub(crate) fn resolve(provider_id: &str) -> Result<Arc<dyn Embedding>, BaseError> {
    let id = provider_id.trim();
    if id.is_empty() {
        return Err(config_error("host embedding provider_id must not be blank"));
    }
    let guard = registry()
        .lock()
        .map_err(|_| config_error("host embedding registry lock poisoned"))?;
    let entry = guard
        .get(id)
        .ok_or_else(|| config_error(format!("host embedding provider is not registered: {id}")))?;
    Ok(Arc::new(JniHostEmbedding {
        provider_id: id.to_owned(),
        dimension: entry.dimension,
        callback: Arc::clone(&entry.callback),
    }) as Arc<dyn Embedding>)
}

fn host_embed_call(callback: &GlobalRef, request_json: &str) -> Result<String, BaseError> {
    let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return Err(embedding_error("JVM not initialized"));
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }
        .map_err(|error| embedding_error(format!("failed to reconstruct JavaVM: {error}")))?;
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|error| embedding_error(format!("failed to attach to JVM: {error}")))?;
    crate::helpers::run_in_local_frame(&mut env, StatusCode::RetrievalEmbeddingCallFailed, |env| {
        call_java_embed_callback(env, callback, request_json)
    })
}

fn call_java_embed_callback(
    env: &mut JNIEnv,
    callback: &GlobalRef,
    request_json: &str,
) -> Result<String, BaseError> {
    let j_request = env
        .new_string(request_json)
        .map_err(|error| embedding_error(format!("failed to create JNI string: {error}")))?;
    let j_request = JObject::from(j_request);
    let result = env.call_method(
        callback,
        "onEmbed",
        ON_EMBED_SIG,
        &[JValue::Object(&j_request)],
    );
    match result {
        Ok(value) => {
            let object = value.l().map_err(|error| {
                embedding_error(format!(
                    "host embedding callback returned a non-object: {error}"
                ))
            })?;
            if object.is_null() {
                return Err(embedding_error("host embedding callback returned null"));
            }
            let text = JString::from(object);
            env.get_string(&text).map(|s| s.into()).map_err(|error| {
                let _ = env.exception_clear();
                embedding_error(format!(
                    "failed to read host embedding callback result: {error}"
                ))
            })
        }
        Err(error) => {
            let _ = env.exception_clear();
            Err(embedding_error(format!("Java onEmbed failed: {error}")))
        }
    }
}

#[derive(Deserialize)]
struct HostEmbeddingReply {
    #[serde(default)]
    embeddings: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    error: Option<Value>,
}

fn parse_host_embeddings(
    text: &str,
    expected: usize,
    dimension: i64,
) -> Result<Vec<Vec<f64>>, BaseError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(embedding_error(
            "host embedding callback returned an empty response",
        ));
    }
    let reply: HostEmbeddingReply = serde_json::from_str(trimmed).map_err(|error| {
        embedding_error(format!(
            "host embedding response is not valid JSON: {error}"
        ))
    })?;
    if let Some(error) = reply.error {
        if !error.is_null() {
            let message = error
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string());
            return Err(embedding_error(message));
        }
    }
    let embeddings = reply
        .embeddings
        .ok_or_else(|| embedding_error("host embedding response missing embeddings array"))?;
    if embeddings.len() != expected {
        return Err(embedding_error(format!(
            "host embedding returned {} vectors, expected {expected}",
            embeddings.len()
        )));
    }
    for (index, row) in embeddings.iter().enumerate() {
        if row.len() as i64 != dimension {
            return Err(embedding_error(format!(
                "host embedding vector {index} has dimension {}, expected {dimension}",
                row.len()
            )));
        }
    }
    Ok(embeddings)
}

fn config_error(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::ConfigError, message)
}

fn embedding_error(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::RetrievalEmbeddingCallFailed, message)
}

/// `nativeRegister(String providerId, int dimension, Object callback) -> boolean`。
#[no_mangle]
pub extern "system" fn native_register_embedding(
    mut env: JNIEnv,
    _class: JClass,
    provider_id: JString,
    dimension: jint,
    callback: JObject,
) -> jboolean {
    if provider_id.is_null() {
        log::warn!("JniEmbeddingProvider.register rejected: null provider_id");
        return REGISTER_REJECTED;
    }
    let provider_id = crate::helpers::extract_jstring(&mut env, provider_id);
    let provider_id = provider_id.trim().to_owned();
    if provider_id.is_empty() {
        log::warn!("JniEmbeddingProvider.register rejected: blank provider_id");
        return REGISTER_REJECTED;
    }
    if dimension <= 0 {
        log::warn!("JniEmbeddingProvider.register rejected: non-positive dimension ({dimension})");
        return REGISTER_REJECTED;
    }
    if callback.is_null() {
        log::warn!(
            "JniEmbeddingProvider.register rejected: null callback (provider_id={provider_id})"
        );
        return REGISTER_REJECTED;
    }
    let global = match env.new_global_ref(&callback) {
        Ok(value) => value,
        Err(error) => {
            let _ = env.exception_clear();
            log::warn!(
                "JniEmbeddingProvider.register failed to create GlobalRef for {provider_id}: {error}"
            );
            return REGISTER_REJECTED;
        }
    };
    let mut guard = match registry().lock() {
        Ok(guard) => guard,
        Err(_) => {
            log::warn!("JniEmbeddingProvider.register rejected: poisoned registry");
            return REGISTER_REJECTED;
        }
    };
    if guard.contains_key(&provider_id) {
        log::warn!("JniEmbeddingProvider.register rejected duplicate: {provider_id}");
        return REGISTER_REJECTED;
    }
    guard.insert(
        provider_id.clone(),
        RegisteredEmbedding {
            dimension: i64::from(dimension),
            callback: Arc::new(global),
        },
    );
    log::info!("jni host embedding registered: provider_id={provider_id}, dimension={dimension}");
    JNI_TRUE
}

/// 注册 `JniEmbeddingProvider` 原生方法，供 `JNI_OnLoad` 调用。
pub fn register_embedding_provider_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeRegister"),
        sig: jni::strings::JNIString::from("(Ljava/lang/String;ILjava/lang/Object;)Z"),
        fn_ptr: native_register_embedding as *mut std::ffi::c_void,
    }];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        log::error!("Failed to register JniEmbeddingProvider native methods: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_host_embeddings_accepts_matching_matrix() {
        let reply = r#"{"embeddings":[[0.1,0.2],[0.3,0.4]]}"#;
        let rows = parse_host_embeddings(reply, 2, 2).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], vec![0.1, 0.2]);
    }

    #[test]
    fn parse_host_embeddings_rejects_error_payload_and_bad_dimension() {
        let error = parse_host_embeddings(r#"{"error":"boom"}"#, 1, 2).unwrap_err();
        assert!(error.message().contains("boom"));
        let bad_dim = parse_host_embeddings(r#"{"embeddings":[[1.0]]}"#, 1, 2).unwrap_err();
        assert!(bad_dim.message().contains("dimension"));
    }

    #[test]
    fn resolve_rejects_blank_and_unregistered_ids() {
        assert!(resolve("  ").is_err());
        // 本测试环境没有 JVM，也无法注册回调；只能验证未注册 id 的错误面。
        let error = match resolve("memory-bridge-test-provider") {
            Err(error) => error,
            Ok(_) => panic!("unregistered provider resolved without a JVM registry"),
        };
        assert!(error.message().contains("not registered"));
    }
}
