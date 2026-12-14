//! 由 Java 独立持有的 lite 长期记忆句柄；Agent 另外保留各自的 Arc 引用。
//!
//! 0.2.0 起 AAR 只编译 `memory-longterm-lite` 引擎（快链路 K-V 三元组：
//! write 只走规则抽取零模型、recall = K-V 直查 + 句子向量、记录经宿主
//! 存储 adapter 持久化）。操作面收敛为 `write` / `recall` / `update_record`
//! / `delete_record(s)` 四族，全部经 `operate(id, json)` 调度；引擎创建的
//! 唯一入口是 `createWithStorage`（宿主存储 adapter 必选）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term_memory_lite::{
    LiteDeleteFilter, LiteRecallRequest, LiteUpdateRequest, LiteWriteRequest, LongTermMemoryLite,
    MemoryRecord,
};
use openjiuwen_core::models::BaseMessage;
use serde_json::{json, Value};

use crate::agent_memory::{config_error, redact, response};

const CLASS_PATH: &str = "com/openjiuwen/memory/JniLongTermMemoryLite";

#[derive(Clone)]
pub(crate) struct MemoryHandle {
    pub(crate) engine: Arc<LongTermMemoryLite>,
    pub(crate) secrets: Vec<String>,
}

static MEMORIES: OnceLock<Mutex<HashMap<String, MemoryHandle>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<String, MemoryHandle>> {
    MEMORIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 宿主模式注册入口：把外部构造好的引擎（`createWithStorage` 的产物）
/// 装入句柄表。
pub(crate) fn register_engine(
    engine: Arc<LongTermMemoryLite>,
    secrets: Vec<String>,
) -> Result<String, BaseError> {
    register_memory(MemoryHandle { engine, secrets })
}

fn register_memory(memory: MemoryHandle) -> Result<String, BaseError> {
    let id = uuid::Uuid::new_v4().to_string();
    registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .insert(id.clone(), memory);
    Ok(id)
}

pub(crate) fn get_memory(id: &str) -> Result<MemoryHandle, BaseError> {
    registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .get(id)
        .cloned()
        .ok_or_else(|| config_error("LongTermMemoryLite has been closed or does not exist"))
}

fn remove_memory(id: &str) -> Result<bool, BaseError> {
    Ok(registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .remove(id)
        .is_some())
}

// ---- operate 调度 ----

fn required_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<String, BaseError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| config_error(format!("Memory operation requires {key}")))
}

fn optional_i64(
    object: &serde_json::Map<String, Value>,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, BaseError> {
    let value = match object.get(key) {
        None => default,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| config_error(format!("{key} must be an integer")))?,
    };
    if !(min..=max).contains(&value) {
        return Err(config_error(format!("{key} must be in {min}..={max}")));
    }
    Ok(value)
}

fn optional_f64(
    object: &serde_json::Map<String, Value>,
    key: &str,
    default: f64,
) -> Result<f64, BaseError> {
    let value = match object.get(key) {
        None => default,
        Some(value) => value
            .as_f64()
            .ok_or_else(|| config_error(format!("{key} must be a finite number")))?,
    };
    if !value.is_finite() {
        return Err(config_error(format!("{key} must be a finite number")));
    }
    Ok(value)
}

/// lite 操作调度：`write` / `recall` / `update_record` / `delete_record` /
/// `delete_user_records`（userId 是唯一用户维度，scope 维度已删除）。
async fn operate_memory(
    memory: &LongTermMemoryLite,
    operation_raw: &str,
) -> Result<Value, BaseError> {
    let operation: Value = serde_json::from_str(operation_raw)
        .map_err(|_| config_error("Invalid memory operation JSON"))?;
    let object = operation
        .as_object()
        .ok_or_else(|| config_error("Memory operation must be a JSON object"))?;
    let name = object
        .get("operation")
        .or_else(|| object.get("op"))
        .and_then(Value::as_str)
        .ok_or_else(|| config_error("Memory operation requires operation"))?;

    match name {
        "write" => {
            let user_id = required_string(object, "user_id")?;
            let records: Vec<MemoryRecord> = object
                .get("records")
                .filter(|value| !value.is_null())
                .map(|value| serde_json::from_value(value.clone()))
                .transpose()
                .map_err(|_| config_error("Invalid records"))?
                .unwrap_or_default();
            let messages: Vec<BaseMessage> = if !records.is_empty() {
                Vec::new()
            } else if let Some(query) = object.get("query").filter(|value| !value.is_null()) {
                let query = query
                    .as_str()
                    .filter(|query| !query.trim().is_empty())
                    .ok_or_else(|| config_error("Invalid query"))?;
                serde_json::from_value(json!([{ "role": "user", "content": query }]))
                    .map_err(|_| config_error("Invalid query message"))?
            } else {
                serde_json::from_value(object.get("messages").cloned().ok_or_else(|| {
                    config_error("Memory write requires records, query or messages")
                })?)
                .map_err(|_| config_error("Invalid messages"))?
            };
            let result = memory
                .write_with_records(
                    LiteWriteRequest {
                        messages: &messages,
                        user_id: &user_id,
                    },
                    &records,
                )
                .await?;
            serde_json::to_value(result)
                .map_err(|_| config_error("Failed to serialize memory result"))
        }
        "recall" => {
            let user_id = required_string(object, "user_id")?;
            let query = object
                .get("query")
                .and_then(Value::as_str)
                .filter(|query| !query.trim().is_empty())
                .map(str::to_owned);
            let top_k = optional_i64(object, "top_k", 5, 1, 100)?;
            let threshold = optional_f64(object, "threshold", 0.5)?;
            let result = memory
                .recall(LiteRecallRequest {
                    user_id: &user_id,
                    query: query.as_deref(),
                    top_k,
                    threshold,
                })
                .await?;
            serde_json::to_value(result)
                .map_err(|_| config_error("Failed to serialize memory result"))
        }
        "update_record" => {
            let user_id = required_string(object, "user_id")?;
            let subject = required_string(object, "subject")?;
            let relation = required_string(object, "relation")?;
            let new_object = required_string(object, "new_object")?;
            let result = memory
                .update_record(LiteUpdateRequest {
                    user_id: &user_id,
                    subject: &subject,
                    relation: &relation,
                    new_object: &new_object,
                })
                .await?;
            serde_json::to_value(result)
                .map_err(|_| config_error("Failed to serialize memory result"))
        }
        "delete_record" => {
            let user_id = required_string(object, "user_id")?;
            let subject = required_string(object, "subject")?;
            let relation = required_string(object, "relation")?;
            let deleted = memory
                .delete_records(LiteDeleteFilter::Record {
                    user_id: &user_id,
                    subject: &subject,
                    relation: &relation,
                })
                .await?;
            Ok(json!({"deleted": deleted}))
        }
        "delete_user_records" => {
            let user_id = required_string(object, "user_id")?;
            let deleted = memory
                .delete_records(LiteDeleteFilter::User { user_id: &user_id })
                .await?;
            Ok(json!({"deleted": deleted}))
        }
        _ => Err(config_error("Unsupported memory operation")),
    }
}

fn read_string(env: &mut JNIEnv, value: JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(config_error(
            "LongTermMemoryLite arguments must not be null",
        ));
    }
    env.get_string(&value)
        .map(|value| value.into())
        .map_err(|_| config_error("Invalid LongTermMemoryLite string argument"))
}

/// 注册 Java lite 记忆类的原生方法，兼容缺少该类的旧版 SDK。
pub fn register_long_term_memory_methods(env: &mut JNIEnv) {
    let methods = [(
        "destroy",
        "(Ljava/lang/String;)Ljava/lang/String;",
        native_destroy as *mut std::ffi::c_void,
    )]
    .map(|(name, sig, fn_ptr)| jni::NativeMethod {
        name: name.into(),
        sig: sig.into(),
        fn_ptr,
    });
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        // 旧版 SDK 没有这个类；不要让待处理异常阻断后续 JNI 注册。
        let _ = env.exception_clear();
        log::warn!("LongTermMemoryLite JNI methods unavailable: {error}");
        return;
    }

    // 扩展方法单独注册，避免旧版 Java 类缺少某个扩展方法时阻断原有句柄释放接口。
    let extensions = [jni::NativeMethod {
        name: "operate".into(),
        sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
        fn_ptr: native_operate as *mut std::ffi::c_void,
    }];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &extensions) {
        let _ = env.exception_clear();
        log::debug!("LongTermMemoryLite extension methods unavailable in this Java SDK: {error}");
    }
}

extern "system" fn native_operate(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    operation: JString,
) -> jstring {
    let mut secrets = Vec::new();
    let result = (|| {
        let id = read_string(&mut env, id)?;
        let operation = read_string(&mut env, operation)?;
        let memory = get_memory(&id)?;
        secrets = memory.secrets.clone();
        if let Ok(value) = serde_json::from_str::<Value>(&operation) {
            crate::agent_memory::collect_secrets(&value, &mut secrets);
        }
        crate::diagnostics::info("operation.input", || redact(&operation, &secrets));
        crate::TOKIO_RUNTIME.block_on(operate_memory(&memory.engine, &operation))
    })();
    crate::diagnostics::info("operation.output", || match &result {
        Ok(value) => redact(&value.to_string(), &secrets),
        Err(error) => redact(error.message(), &secrets),
    });
    response(&mut env, result, &secrets)
}

extern "system" fn native_destroy(mut env: JNIEnv, _class: JClass, id: JString) -> jstring {
    let result = read_string(&mut env, id)
        .and_then(|id| remove_memory(&id))
        .map(|removed| json!({"status":"ok", "removed":removed}));
    response(&mut env, result, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 引擎需要宿主存储契约；测试用最小替身（lite 引擎不触它的全部面）。
    struct NullStorage;

    impl openjiuwen_core::memory::long_term_memory_lite::HostMemoryStorage for NullStorage {
        fn initialize(
            &self,
            _request: &openjiuwen_core::memory::long_term_memory_lite::HostStorageInitRequest,
        ) -> Result<(), BaseError> {
            Ok(())
        }
        fn read(&self, operation: &str, _payload: &Value) -> Result<Value, BaseError> {
            Err(config_error(format!("unexpected read: {operation}")))
        }
        fn commit(
            &self,
            _batch: &openjiuwen_core::memory::long_term_memory_lite::HostStorageWriteBatch,
        ) -> Result<(), BaseError> {
            Ok(())
        }
    }

    fn engine() -> Arc<LongTermMemoryLite> {
        Arc::new(
            crate::TOKIO_RUNTIME
                .block_on(
                    LongTermMemoryLite::builder()
                        .storage(
                            Arc::new(NullStorage) as std::sync::Arc<
                                dyn openjiuwen_core::memory::long_term_memory_lite::HostMemoryStorage,
                            >,
                            false,
                        )
                        .build(),
                )
                .expect("build engine"),
        )
    }

    #[test]
    fn closed_handle_rejects_lookup_without_invalidating_retained_engine() {
        let engine = engine();
        let weak = Arc::downgrade(&engine);
        let id = register_engine(engine, Vec::new()).unwrap();
        let attached = get_memory(&id).unwrap();
        assert!(remove_memory(&id).unwrap());
        assert!(get_memory(&id).is_err());
        assert!(!remove_memory(&id).unwrap());
        assert!(weak.upgrade().is_some());
        drop(attached);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn unknown_handle_errors_do_not_echo_the_handle() {
        let input = "credential-like-untrusted-handle";
        let error = get_memory(input).err().unwrap();
        assert!(!error.message().contains(input));
    }

    #[test]
    fn unsupported_or_malformed_operations_are_rejected() {
        let memory = engine();
        for request in [
            "not-json",
            "[]",
            "{}",
            r#"{"operation":"unknown"}"#,
            // 旧操作面（完整版引擎的）在 lite AAR 中是明确拒绝
            r#"{"operation":"search_user_mem"}"#,
            r#"{"operation":"add_messages_full"}"#,
            // scope 维度已删除：scope 级操作在 lite AAR 中明确拒绝
            r#"{"operation":"delete_scope_records","scope_id":"s1"}"#,
        ] {
            assert!(
                crate::TOKIO_RUNTIME
                    .block_on(operate_memory(&memory, request))
                    .is_err(),
                "{request}"
            );
        }
    }

    #[test]
    fn redact_still_masks_registered_secrets() {
        let masked = redact("token abc123 leaked", &["abc123".to_string()]);
        assert_eq!(masked, "token [REDACTED] leaked");
    }

    #[test]
    fn build_error_shape_is_unchanged() {
        let error = openjiuwen_core::common::exception::build_error(
            openjiuwen_core::common::exception::StatusCode::ConfigError,
            "shape probe",
        );
        assert!(!error.message().is_empty());
    }
}
