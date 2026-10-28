//! Independently owned Java LongTermMemory handles. Agents retain their own Arc.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{JClass, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use openjiuwen_core::common::exception::{build_error, BaseError};
use openjiuwen_core::memory::long_term::LongTermMemory;
use openjiuwen_core::models::{Model, ModelClientConfig, ModelRequestConfig};
use serde_json::{json, Value};

use crate::agent_memory::{
    collect_secrets, config_error, redact, response, search_memory, MemoryConfig,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniLongTermMemory";

#[derive(Clone)]
pub(crate) struct MemoryHandle {
    pub(crate) engine: Arc<LongTermMemory>,
    pub(crate) vector_enabled: bool,
    pub(crate) secrets: Vec<String>,
}

static MEMORIES: OnceLock<Mutex<HashMap<String, MemoryHandle>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<String, MemoryHandle>> {
    MEMORIES.get_or_init(|| Mutex::new(HashMap::new()))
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
        .ok_or_else(|| config_error("LongTermMemory has been closed or does not exist"))
}

fn remove_memory(id: &str) -> Result<bool, BaseError> {
    // 这里只释放 Java 宿主的所有权；已装配的 Agent 自己持有 Arc，继续可用。
    Ok(registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .remove(id)
        .is_some())
}

async fn create_memory(
    client_raw: &str,
    request_raw: &str,
    memory_raw: &str,
) -> Result<Value, BaseError> {
    let client_value: Value = serde_json::from_str(client_raw)
        .map_err(|_| config_error("Invalid memory model client JSON"))?;
    let request_value: Value = serde_json::from_str(request_raw)
        .map_err(|_| config_error("Invalid memory model request JSON"))?;
    let memory_value: Value = serde_json::from_str(memory_raw)
        .map_err(|_| config_error("Invalid memory configuration JSON"))?;
    let mut secrets = Vec::new();
    for value in [&client_value, &request_value, &memory_value] {
        collect_secrets(value, &mut secrets);
    }
    let result = async {
        let client: ModelClientConfig = serde_json::from_value(client_value)
            .map_err(|_| config_error("Invalid memory model client configuration"))?;
        let request: ModelRequestConfig = serde_json::from_value(request_value)
            .map_err(|_| config_error("Invalid memory model request configuration"))?;
        let config: MemoryConfig = serde_json::from_value(memory_value)
            .map_err(|_| config_error("Invalid memory configuration fields"))?;
        let vector_enabled = config.embedding.is_some();
        let engine = config.build(Model::new(client, Some(request))?).await?;
        let memory_id = register_memory(MemoryHandle {
            engine,
            vector_enabled,
            secrets: secrets.clone(),
        })?;
        Ok(json!({"status":"ok", "memory_id":memory_id}))
    }
    .await;
    result
        .map_err(|error: BaseError| build_error(error.status(), redact(error.message(), &secrets)))
}

fn read_string(env: &mut JNIEnv, value: JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(config_error("LongTermMemory arguments must not be null"));
    }
    env.get_string(&value)
        .map(|value| value.into())
        .map_err(|_| config_error("Invalid LongTermMemory string argument"))
}

pub fn register_long_term_memory_methods(env: &mut JNIEnv) {
    let methods = [
        ("create", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", native_create as *mut std::ffi::c_void),
        ("search", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)Ljava/lang/String;", native_search as *mut std::ffi::c_void),
        ("destroy", "(Ljava/lang/String;)Ljava/lang/String;", native_destroy as *mut std::ffi::c_void),
    ].map(|(name, sig, fn_ptr)| jni::NativeMethod { name: name.into(), sig: sig.into(), fn_ptr });
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        // 旧版 SDK 没有这个类；不要让待处理异常阻断后续 JNI 注册。
        let _ = env.exception_clear();
        log::warn!("LongTermMemory JNI methods unavailable: {error}");
    }
}

extern "system" fn native_create(
    mut env: JNIEnv,
    _class: JClass,
    client: JString,
    request: JString,
    config: JString,
) -> jstring {
    let result = (|| {
        let client = read_string(&mut env, client)?;
        let request = read_string(&mut env, request)?;
        let config = read_string(&mut env, config)?;
        crate::TOKIO_RUNTIME.block_on(create_memory(&client, &request, &config))
    })();
    response(&mut env, result, &[])
}

extern "system" fn native_search(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    query: JString,
    user: JString,
    scope: JString,
    limit: jint,
) -> jstring {
    let mut secrets = Vec::new();
    let result = (|| {
        let id = read_string(&mut env, id)?;
        let query = read_string(&mut env, query)?;
        let user = read_string(&mut env, user)?;
        let scope = read_string(&mut env, scope)?;
        let memory = get_memory(&id)?;
        secrets = memory.secrets.clone();
        crate::TOKIO_RUNTIME.block_on(search_memory(
            &memory.engine,
            memory.vector_enabled,
            &query,
            &user,
            &scope,
            limit,
        ))
    })();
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

    #[test]
    fn closed_handle_rejects_lookup_without_invalidating_retained_engine() {
        let engine = Arc::new(LongTermMemory::new());
        let weak = Arc::downgrade(&engine);
        let id = register_memory(MemoryHandle {
            engine,
            vector_enabled: false,
            secrets: Vec::new(),
        })
        .unwrap();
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

    #[tokio::test]
    async fn invalid_model_configuration_does_not_expose_credentials() {
        let secret = "memory-test-secret";
        let error = create_memory(
            r#"{"client_id":"test","client_provider":"unknown-provider-memory-test-secret","api_key":"memory-test-secret","api_base":"https://invalid.local/v1"}"#,
            r#"{"model_name":"memory-test"}"#,
            r#"{"sqlite_path":":memory:"}"#,
        ).await.err().unwrap();
        assert!(!error.message().contains(secret));
        assert!(error.message().contains("[REDACTED]"));
    }
}
