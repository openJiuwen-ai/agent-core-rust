//! JSON JNI boundary for the application LLMAgent and its shared memory engine.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use openjiuwen_core::agents::{BaseAgent, LLMAgent, LLMAgentConfig, LLMAgentMemoryRail};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::memory::long_term::{LongTermMemory, VariableNames};
use openjiuwen_core::memory::long_term_memory_contract::MemorySearchRequest;
use openjiuwen_core::store::{EmbeddingConfig, OpenAiCompatibleEmbedding};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::helpers::{get_field_string, new_jstring};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniLLMAgent";
type SharedAgent = Arc<tokio::sync::Mutex<NativeAgent>>;
static AGENTS: OnceLock<Mutex<HashMap<String, SharedAgent>>> = OnceLock::new();

struct NativeAgent {
    agent: LLMAgent,
    secrets: Vec<String>,
    vector_memory_enabled: bool,
    memory_assembly: MemoryAssembly,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum MemoryAssembly {
    #[default]
    Direct,
    Rail,
}

impl MemoryAssembly {
    fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Rail => "rail",
        }
    }
}

#[derive(Deserialize)]
struct MemoryConfig {
    sqlite_path: String,
    /// 默认兼容直接注入；Rail 模式通过公开的 register_rail 接口装配。
    #[serde(default)]
    assembly_mode: MemoryAssembly,
    /// Absent when the caller explicitly selects persistent variables/messages
    /// only.  Keeping this optional is important: constructing an embedding
    /// client here would cause every variable-only agent to issue a provider
    /// request during memory startup or writes.
    #[serde(default)]
    embedding: Option<EmbeddingSettings>,
}

#[derive(Deserialize)]
struct EmbeddingSettings {
    model_name: String,
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    dimension: i64,
}

impl MemoryConfig {
    fn validate(&self) -> Result<(), BaseError> {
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
}

fn config_error(message: &str) -> BaseError {
    build_error(StatusCode::ConfigError, message)
}

fn read_string(env: &mut JNIEnv, value: JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(config_error("LLMAgent string argument must not be null"));
    }
    match env.get_string(&value) {
        Ok(value) => Ok(value.into()),
        Err(_) => {
            let _ = env.exception_clear();
            Err(config_error("Invalid LLMAgent string argument"))
        }
    }
}

macro_rules! read_argument {
    ($env:expr, $value:expr) => {
        match read_string($env, $value) {
            Ok(value) => value,
            Err(error) => return response($env, Err(error), &[]),
        }
    };
}

fn registry() -> &'static Mutex<HashMap<String, SharedAgent>> {
    AGENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_agent(env: &mut JNIEnv, object: &JObject) -> Result<SharedAgent, BaseError> {
    let id = get_field_string(env, object, "agentId");
    // This boundary returns JSON errors; do not carry a failed field lookup's
    // pending Java exception into the next JNI allocation.
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err(build_error(
            StatusCode::SessionError,
            "Invalid LLMAgent handle",
        ));
    }
    registry()
        .lock()
        .map_err(|_| build_error(StatusCode::SessionError, "LLMAgent registry unavailable"))?
        .get(&id)
        .cloned()
        .ok_or_else(|| build_error(StatusCode::SessionError, "LLMAgent has been destroyed"))
}

fn redact(message: &str, secrets: &[String]) -> String {
    let mut result = message.to_string();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        result = result.replace(secret, "[REDACTED]");
    }
    result
}

fn response(env: &mut JNIEnv, result: Result<Value, BaseError>, secrets: &[String]) -> jstring {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return new_jstring(env, &json!({"code":120100,"message":"LLMAgent JNI argument conversion failed","result_type":"error"}).to_string());
    }
    let value = result.unwrap_or_else(|error| {
        json!({"code":error.code(), "status":error.status().name(),
            "message":redact(error.message(), secrets), "result_type":"error"})
    });
    new_jstring(env, &value.to_string())
}

fn collect_secrets(value: &Value, secrets: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if ["api_key", "apiKey", "authorization", "Authorization"].contains(&key.as_str()) {
                    if let Some(secret) = value.as_str().filter(|secret| !secret.is_empty()) {
                        secrets.push(secret.to_string());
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

async fn create_agent(
    config_json: &str,
    memory_json: &str,
) -> Result<(String, Vec<String>), BaseError> {
    // Never include supplied JSON (which contains credentials) in parse errors.
    let config_value: Value = serde_json::from_str(config_json)
        .map_err(|_| config_error("Invalid LLMAgent config JSON"))?;
    let memory_value: Value = serde_json::from_str(memory_json)
        .map_err(|_| config_error("Invalid memory config JSON"))?;
    let mut secrets = Vec::new();
    collect_secrets(&config_value, &mut secrets);
    collect_secrets(&memory_value, &mut secrets);
    let config: LLMAgentConfig = serde_json::from_value(config_value)
        .map_err(|_| config_error("Invalid LLMAgent configuration fields"))?;
    let memory_config: MemoryConfig = serde_json::from_value(memory_value)
        .map_err(|_| config_error("Invalid memory configuration fields"))?;
    memory_config.validate()?;
    let vector_memory_enabled = memory_config.embedding.is_some();
    let memory_assembly = memory_config.assembly_mode;
    let result = async {
        config.validate()?;
        let extraction_model = config.build_model()?;
        let memory = Arc::new(match memory_config.embedding {
            Some(embedding) => {
                let embedding_config = EmbeddingConfig {
                    model_name: embedding.model_name,
                    base_url: embedding.base_url,
                    api_key: embedding.api_key,
                };
                let embedding = Arc::new(
                    OpenAiCompatibleEmbedding::new(&embedding_config)
                        .with_dimension(embedding.dimension),
                );
                LongTermMemory::with_sqlite_store(
                    &memory_config.sqlite_path,
                    extraction_model,
                    embedding,
                )
                .await?
            }
            None => {
                LongTermMemory::with_sqlite_store_without_embedding(
                    &memory_config.sqlite_path,
                    extraction_model,
                )
                .await?
            }
        });
        let mut agent = LLMAgent::new(config)?;
        // Memory 由宿主显式构建，两种入口共用同一持久化引擎及记忆生命周期。
        match memory_assembly {
            MemoryAssembly::Direct => {
                agent.set_memory(memory);
            }
            MemoryAssembly::Rail => {
                agent
                    .register_rail(Box::new(LLMAgentMemoryRail::new(memory)))
                    .await?;
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        registry()
            .lock()
            .map_err(|_| build_error(StatusCode::SessionError, "LLMAgent registry unavailable"))?
            .insert(
                id.clone(),
                Arc::new(tokio::sync::Mutex::new(NativeAgent {
                    agent,
                    secrets: secrets.clone(),
                    vector_memory_enabled,
                    memory_assembly,
                })),
            );
        Ok((id, secrets.clone()))
    }
    .await;
    result
        .map_err(|error: BaseError| build_error(error.status(), redact(error.message(), &secrets)))
}

pub fn register_llm_agent_methods(env: &mut JNIEnv) {
    let methods = [
        (
            "nativeCreate",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            native_create as *mut std::ffi::c_void,
        ),
        (
            "invoke",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            native_invoke as *mut std::ffi::c_void,
        ),
        (
            "waitForMemory",
            "()Ljava/lang/String;",
            native_wait as *mut std::ffi::c_void,
        ),
        (
            "searchMemory",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)Ljava/lang/String;",
            native_search as *mut std::ffi::c_void,
        ),
        (
            "destroy",
            "()Ljava/lang/String;",
            native_destroy as *mut std::ffi::c_void,
        ),
    ]
    .map(|(name, sig, fn_ptr)| jni::NativeMethod {
        name: name.into(),
        sig: sig.into(),
        fn_ptr,
    });
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        // An older SDK may lack this class/method. Clear FindClass or
        // RegisterNatives exceptions so the remaining JNI_OnLoad registrations
        // can continue safely on ART.
        let _ = env.exception_clear();
        log::error!("Failed to register LLMAgent JNI methods: {error}");
    }
}

extern "system" fn native_create(
    mut env: JNIEnv,
    _class: JClass,
    config: JString,
    memory: JString,
) -> jstring {
    let config = read_argument!(&mut env, config);
    let memory = read_argument!(&mut env, memory);
    let result = crate::TOKIO_RUNTIME
        .block_on(create_agent(&config, &memory))
        .map(|(id, _)| json!({"agent_id":id}));
    response(&mut env, result, &[])
}

extern "system" fn native_invoke(
    mut env: JNIEnv,
    object: JObject,
    inputs: JString,
    conversation: JString,
) -> jstring {
    let handle = match get_agent(&mut env, &object) {
        Ok(handle) => handle,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let raw_inputs = read_argument!(&mut env, inputs);
    let conversation = if conversation.is_null() {
        None
    } else {
        Some(read_argument!(&mut env, conversation)).filter(|value| !value.is_empty())
    };
    let (result, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let mut holder = handle.lock().await;
        let result = async {
            let mut inputs: Value = serde_json::from_str(&raw_inputs)
                .map_err(|_| config_error("Invalid invoke inputs JSON"))?;
            let map = inputs
                .as_object_mut()
                .ok_or_else(|| config_error("Invoke inputs must be an object"))?;
            if let Some(id) = conversation {
                map.insert("conversation_id".into(), Value::String(id));
            }
            holder.agent.invoke(inputs, None).await
        }
        .await;
        (result, holder.secrets.clone())
    });
    response(&mut env, result, &secrets)
}

extern "system" fn native_wait(mut env: JNIEnv, object: JObject) -> jstring {
    let handle = match get_agent(&mut env, &object) {
        Ok(handle) => handle,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let (result, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let mut holder = handle.lock().await;
        let result = holder
            .agent
            .wait_for_memory()
            .await
            .map(|()| json!({"status":"ok"}));
        (result, holder.secrets.clone())
    });
    response(&mut env, result, &secrets)
}

extern "system" fn native_search(
    mut env: JNIEnv,
    object: JObject,
    query: JString,
    user: JString,
    scope: JString,
    limit: jint,
) -> jstring {
    let handle = match get_agent(&mut env, &object) {
        Ok(handle) => handle,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let query = read_argument!(&mut env, query);
    let user = read_argument!(&mut env, user);
    let scope = read_argument!(&mut env, scope);
    let (result, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let holder = handle.lock().await;
        let result = async {
            if user.trim().is_empty() || scope.trim().is_empty() || !(1..=1000).contains(&limit) {
                return Err(config_error(
                    "Memory search requires user_id, scope_id, and limit in 1..1000",
                ));
            }
            let memory = holder
                .agent
                .memory()
                .ok_or_else(|| config_error("LLMAgent memory is not enabled"))?;
            let vector_memory_enabled = holder.vector_memory_enabled;
            let variables = memory
                .get_variables(VariableNames::All, &user, &scope)
                .await?;
            let total = memory.user_mem_total_num(&user, &scope).await?;
            let memories = if query.trim().is_empty() || !vector_memory_enabled {
                Vec::new()
            } else {
                memory
                    .search_user_mem(MemorySearchRequest {
                        query: &query,
                        num: i64::from(limit),
                        user_id: &user,
                        scope_id: &scope,
                        threshold: 0.0,
                    })
                    .await?
            };
            Ok(
                json!({"memories":memories, "variables":variables, "total":total,
                "memory_assembly":holder.memory_assembly.as_str(),
                "vector_index_persistence":"process", "vector_index_lifetime":"memory_engine"}),
            )
        }
        .await;
        (result, holder.secrets.clone())
    });
    response(&mut env, result, &secrets)
}

extern "system" fn native_destroy(mut env: JNIEnv, object: JObject) -> jstring {
    let id = get_field_string(&mut env, &object, "agentId");
    let handle = match registry().lock() {
        Ok(mut registry) => registry.remove(&id),
        Err(_) => {
            return response(
                &mut env,
                Err(build_error(
                    StatusCode::SessionError,
                    "LLMAgent registry unavailable",
                )),
                &[],
            )
        }
    };
    let Some(handle) = handle else {
        return response(&mut env, Ok(json!({"status":"ok"})), &[]);
    };
    let (result, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let mut holder = handle.lock().await;
        let result = holder
            .agent
            .wait_for_memory()
            .await
            .map(|()| json!({"status":"ok"}));
        (result, holder.secrets.clone())
    });
    response(&mut env, result, &secrets)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_config_rejects_nonpositive_dimensions() {
        let config: MemoryConfig = serde_json::from_value(json!({"sqlite_path":"test.sqlite",
            "embedding":{"model_name":"e","base_url":"https://example.com","dimension":0}}))
        .unwrap();
        assert!(config.validate().is_err());
    }
    #[test]
    fn memory_config_allows_variable_only_mode_without_embedding() {
        let config: MemoryConfig =
            serde_json::from_value(json!({"sqlite_path":"test.sqlite"})).unwrap();
        assert!(config.validate().is_ok());
        assert!(config.embedding.is_none());
        assert_eq!(config.assembly_mode, MemoryAssembly::Direct);
    }
    #[test]
    fn memory_config_accepts_both_assembly_modes() {
        for (mode, expected) in [
            ("direct", MemoryAssembly::Direct),
            ("rail", MemoryAssembly::Rail),
        ] {
            let config: MemoryConfig = serde_json::from_value(json!({
                "sqlite_path":"test.sqlite", "assembly_mode":mode
            }))
            .unwrap();
            assert!(config.validate().is_ok());
            assert_eq!(config.assembly_mode, expected);
            assert_eq!(config.assembly_mode.as_str(), mode);
        }
    }
    #[test]
    fn memory_config_rejects_unknown_or_null_assembly_modes() {
        for mode in [json!("invalid"), json!(null), json!(7)] {
            assert!(serde_json::from_value::<MemoryConfig>(json!({
                "sqlite_path":"test.sqlite", "assembly_mode":mode
            }))
            .is_err());
        }
    }
    #[test]
    fn nested_credentials_are_redacted() {
        let mut secrets = Vec::new();
        collect_secrets(
            &json!({"model":{"model_info":{"api_key":"test-secret"}},
            "embedding":{"api_key":"embedding-secret"}}),
            &mut secrets,
        );
        assert_eq!(
            redact("test-secret/embedding-secret", &secrets),
            "[REDACTED]/[REDACTED]"
        );
    }
}
