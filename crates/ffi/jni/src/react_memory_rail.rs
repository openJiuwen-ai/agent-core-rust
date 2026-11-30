//! JNI adapter for attaching the standalone ReAct long-term memory rail.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use openjiuwen_core::agents::rail::AgentRail;
use openjiuwen_core::agents::{BaseAgent, ReActAgent, ReActAgentMemoryRail};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term::LongTermMemory;
use openjiuwen_core::memory::long_term_memory_contract::AgentMemoryConfig;

use crate::agent_memory::{config_error, response};
use crate::jni_agent_lifecycle::{
    agent_instance_key, register_agent_cleanup, unregister_agent_cleanup,
};
use crate::long_term_memory::MemoryHandle;
use openjiuwen_core::agents::agent_registry::get_react_agent_instance;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniReActAgentMemoryRail";

/// 本 .so（core AAR）内嵌的 openjiuwen-core 构建指纹，由 build.rs 注入（与
/// crates/ffi/jni-memory 的同构 build.rs 保持同一算法）。跨 .so 桥用它校验
/// memory AAR 与 core AAR 是否取自同一批 core 源码——指纹不一致意味着两侧
/// 静态链接的 core 类型布局可能不同，`Arc::from_raw` 将是未定义行为，
/// 必须在触碰指针之前拒绝装配。
const CORE_BUILD_ID: &str = env!("OPENJIUWEN_CORE_BUILD_ID");

/// 跨 .so 桥的 engineInfo 快照（memory .so 的 `engineInfo(id)` JSON）。
struct EngineBridgeInfo {
    engine_ptr: usize,
    vector_enabled: bool,
    build_id: String,
}

/// 解析 engineInfo 快照。`engine_ptr` 为十进制字符串——memory 侧刻意不用
/// JSON 数字，防任何中间层按 double 解析引入精度歧义；本侧同样拒绝数字形态。
fn parse_engine_info(raw: &str) -> Result<EngineBridgeInfo, BaseError> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| config_error("Invalid engine info JSON"))?;
    let object = value
        .as_object()
        .ok_or_else(|| config_error("Engine info must be a JSON object"))?;
    let engine_ptr = object
        .get("engine_ptr")
        .and_then(serde_json::Value::as_str)
        .and_then(|text| text.parse::<usize>().ok())
        .filter(|ptr| *ptr != 0)
        .ok_or_else(|| config_error("Engine info requires a non-zero engine_ptr string"))?;
    let vector_enabled = object
        .get("vector_enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let build_id = object
        .get("build_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(EngineBridgeInfo {
        engine_ptr,
        vector_enabled,
        build_id,
    })
}

/// 校验 memory AAR 携带来的构建指纹；缺失或不一致一律拒绝（绝不进入 from_raw）。
fn verify_build_id(incoming: &str) -> Result<(), BaseError> {
    if !incoming.is_empty() && incoming == CORE_BUILD_ID {
        Ok(())
    } else {
        Err(config_error(
            "openjiuwen-core build fingerprint mismatch: the memory AAR and the core AAR \
             were built from different core sources; rebuild both AARs from the same commit",
        ))
    }
}

/// 把 memory .so 导出的借用指针恢复为 `Arc`（clone 给 rail 长期持有）后立即
/// `into_raw` 原样归还——计数守恒：借用仍由 memory .so 的侧表托管（其 destroy
/// 统一释放），rail 持有自己的一份独立引用，close() 不影响 rail。
/// 返回 (rail 引用, 归还的指针值；恒等于入参)。
///
/// # Safety
/// `ptr` 必须来自同一构建指纹（先经 [`verify_build_id`]）的 memory .so
/// `engineInfo` 导出，且该借用在其侧表仍在册（destroy 之前）。
unsafe fn adopt_engine_ptr(ptr: usize) -> (Arc<LongTermMemory>, usize) {
    // from_raw 是 unsafe 边界：把裸指针恢复为拥有所有权的 Arc；
    // into_raw 安全（仅转回裸指针，不动计数）。
    let recovered = unsafe { Arc::from_raw(ptr as *const LongTermMemory) };
    let rail_engine = recovered.clone();
    let returned = Arc::into_raw(recovered) as usize;
    (rail_engine, returned)
}

#[derive(Clone, Default)]
struct MemoryMetadata {
    secrets: Vec<String>,
    attachment_id: Option<String>,
    rail: Option<ReActAgentMemoryRail>,
    rail_key: Option<usize>,
    cleanup_id: Option<u64>,
}

static MEMORY_METADATA: OnceLock<Mutex<HashMap<usize, MemoryMetadata>>> = OnceLock::new();

fn metadata_registry() -> &'static Mutex<HashMap<usize, MemoryMetadata>> {
    MEMORY_METADATA.get_or_init(|| Mutex::new(HashMap::new()))
}

fn metadata(agent_key: usize) -> MemoryMetadata {
    metadata_registry()
        .lock()
        .expect("ReAct memory metadata lock")
        .get(&agent_key)
        .cloned()
        .unwrap_or_default()
}

fn store_metadata(agent_key: usize, metadata: MemoryMetadata) {
    metadata_registry()
        .lock()
        .expect("ReAct memory metadata lock")
        .insert(agent_key, metadata);
}

fn remove_metadata(agent_key: usize) {
    metadata_registry()
        .lock()
        .expect("ReAct memory metadata lock")
        .remove(&agent_key);
}

fn is_current_agent(instance_id: &str, agent: &Arc<tokio::sync::Mutex<ReActAgent>>) -> bool {
    get_react_agent_instance(instance_id).is_some_and(|registered| Arc::ptr_eq(&registered, agent))
}

async fn install_rail(
    agent: &mut ReActAgent,
    engine: std::sync::Arc<LongTermMemory>,
    scope_id: &str,
    config: AgentMemoryConfig,
    vector_enabled: bool,
    metadata: &mut MemoryMetadata,
) -> Result<(), BaseError> {
    let rail = ReActAgentMemoryRail::new(engine)
        .with_config(scope_id, config)
        .with_vector_enabled(vector_enabled);
    let boxed: Box<dyn AgentRail> = Box::new(rail.clone());
    let key = boxed.as_ref() as *const dyn AgentRail as *const () as usize;
    agent.register_rail(boxed).await?;
    if let Some(old_key) = metadata.rail_key {
        if let Err(error) = agent.unregister_rail_by_key(old_key).await {
            let _ = agent.unregister_rail_by_key(key).await;
            return Err(error);
        }
    }
    metadata.rail = Some(rail);
    metadata.rail_key = Some(key);
    Ok(())
}

async fn remove_rail(
    agent: &mut ReActAgent,
    metadata: &mut MemoryMetadata,
) -> Result<(), BaseError> {
    if let Some(key) = metadata.rail_key {
        agent.unregister_rail_by_key(key).await?;
    }
    metadata.rail = None;
    metadata.rail_key = None;
    metadata.attachment_id = None;
    metadata.secrets.clear();
    Ok(())
}

async fn attach_memory(
    agent: &mut ReActAgent,
    memory: MemoryHandle,
    scope_id: &str,
    config: AgentMemoryConfig,
    attachment_id: &str,
    metadata: &mut MemoryMetadata,
) -> Result<serde_json::Value, BaseError> {
    if attachment_id.trim().is_empty() {
        return Err(config_error("Memory attachment id must not be empty"));
    }
    let MemoryHandle {
        engine,
        vector_enabled,
        secrets,
    } = memory;
    install_rail(agent, engine, scope_id, config, vector_enabled, metadata).await?;
    metadata.secrets = secrets;
    metadata.attachment_id = Some(attachment_id.to_owned());
    Ok(serde_json::json!({
        "status":"ok",
        "agent_type":"react",
        "memory_rail_registered":metadata.rail.is_some(),
        "attachment_id":attachment_id
    }))
}

async fn detach_memory(
    agent: &mut ReActAgent,
    attachment_id: &str,
    metadata: &mut MemoryMetadata,
) -> Result<serde_json::Value, BaseError> {
    if metadata.attachment_id.as_deref() != Some(attachment_id) {
        return Ok(serde_json::json!({"status":"ok", "detached":false}));
    }
    remove_rail(agent, metadata).await?;
    Ok(serde_json::json!({
        "status":"ok",
        "detached":true,
        "memory_rail_registered":false
    }))
}

fn read_string(env: &mut JNIEnv, value: JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(config_error("Memory rail arguments must not be null"));
    }
    env.get_string(&value)
        .map(|value| value.into())
        .map_err(|_| config_error("Invalid memory rail string argument"))
}

fn result(
    env: &mut JNIEnv,
    secrets: &[String],
    value: Result<serde_json::Value, BaseError>,
) -> jstring {
    response(env, value, secrets)
}

pub fn register_react_agent_memory_rail_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: "attach".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_attach as *mut std::ffi::c_void,
        },
        // 跨 .so Arc 桥：engineInfo 快照携带借用指针/元数据/构建指纹。
        jni::NativeMethod {
            name: "attachWithEnginePtr".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_attach_with_engine_ptr as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: "detach".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_detach as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: "waitForMemory".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_wait_for_memory as *mut std::ffi::c_void,
        },
    ];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        let _ = env.exception_clear();
        log::warn!("ReActAgent memory rail JNI methods unavailable: {error}");
    }
}

/// attach 的公共收尾（两种装配路径共用）：锁 agent → 校验存活 → install_rail →
/// 元数据与清理回调记账。返回 (结果, 响应脱敏 secrets)；memory.secrets 会并入
/// 在册 secrets。
async fn attach_locked(
    handle: &Arc<tokio::sync::Mutex<ReActAgent>>,
    instance_id: &str,
    agent_key: usize,
    memory: MemoryHandle,
    scope_id: &str,
    config: AgentMemoryConfig,
    attachment_id: &str,
) -> (Result<serde_json::Value, BaseError>, Vec<String>) {
    let mut agent = handle.lock().await;
    if !is_current_agent(instance_id, handle) {
        return (Err(config_error("ReActAgent has been destroyed")), Vec::new());
    }
    let mut memory_metadata = metadata(agent_key);
    // 响应脱敏集合 = 在册 secrets ∪ 本次 memory 的 secrets。
    let mut secrets = memory_metadata.secrets.clone();
    for secret in &memory.secrets {
        if !secrets.contains(secret) {
            secrets.push(secret.clone());
        }
    }
    let fallback_secrets = secrets.clone();
    let result = attach_memory(
        &mut agent,
        memory,
        scope_id,
        config,
        attachment_id,
        &mut memory_metadata,
    )
    .await;
    if result.is_ok() {
        if memory_metadata.cleanup_id.is_none() {
            let cleanup_key = agent_key;
            memory_metadata.cleanup_id = Some(register_agent_cleanup(handle, move || {
                remove_metadata(cleanup_key);
            }));
        }
        store_metadata(agent_key, memory_metadata.clone());
        (result, memory_metadata.secrets)
    } else {
        (result, fallback_secrets)
    }
}

extern "system" fn native_attach(
    mut env: JNIEnv,
    _class: JClass,
    instance_id: JString,
    attachment_id: JString,
    scope_id: JString,
    memory_id: JString,
    config_json: JString,
) -> jstring {
    let args = (|| {
        Ok((
            read_string(&mut env, instance_id)?,
            read_string(&mut env, attachment_id)?,
            read_string(&mut env, scope_id)?,
            read_string(&mut env, memory_id)?,
            read_string(&mut env, config_json)?,
        ))
    })();
    let (instance_id, attachment_id, scope_id, memory_id, config_json) = match args {
        Ok(args) => args,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return response(
            &mut env,
            Err(config_error("ReActAgent has been destroyed")),
            &[],
        );
    };
    let agent_key = agent_instance_key(&handle);
    let metadata_secrets = metadata(agent_key).secrets;
    let memory = match crate::long_term_memory::get_memory(&memory_id) {
        Ok(memory) => memory,
        Err(error) => return response(&mut env, Err(error), &metadata_secrets),
    };
    let config: AgentMemoryConfig = match serde_json::from_str(&config_json) {
        Ok(config) => config,
        Err(_) => {
            return response(
                &mut env,
                Err(config_error("Invalid memory rail configuration")),
                &metadata_secrets,
            );
        }
    };
    let (attached, response_secrets) = crate::TOKIO_RUNTIME.block_on(attach_locked(
        &handle,
        &instance_id,
        agent_key,
        memory,
        &scope_id,
        config,
        &attachment_id,
    ));
    response(&mut env, attached, &response_secrets)
}

/// 跨 .so Arc 桥装配入口：engineInfo 由 Java 侧反射调用 memory AAR 门面的
/// `nativeEngineInfo()` 取得并原样透传至此（Java 不解析其内容）。
extern "system" fn native_attach_with_engine_ptr(
    mut env: JNIEnv,
    _class: JClass,
    instance_id: JString,
    attachment_id: JString,
    scope_id: JString,
    engine_info_json: JString,
    config_json: JString,
) -> jstring {
    let args = (|| {
        Ok((
            read_string(&mut env, instance_id)?,
            read_string(&mut env, attachment_id)?,
            read_string(&mut env, scope_id)?,
            read_string(&mut env, engine_info_json)?,
            read_string(&mut env, config_json)?,
        ))
    })();
    let (instance_id, attachment_id, scope_id, engine_info_json, config_json) = match args {
        Ok(args) => args,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return response(
            &mut env,
            Err(config_error("ReActAgent has been destroyed")),
            &[],
        );
    };
    let agent_key = agent_instance_key(&handle);
    let config: AgentMemoryConfig = match serde_json::from_str(&config_json) {
        Ok(config) => config,
        Err(_) => {
            return response(
                &mut env,
                Err(config_error("Invalid memory rail configuration")),
                &[],
            );
        }
    };
    // 三道闸顺序固定，前两道失败绝不触碰裸指针：
    // 1) 解析 engineInfo 快照；2) 构建指纹比对；3) 借用指针恢复/守恒归还。
    let info = match parse_engine_info(&engine_info_json) {
        Ok(info) => info,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    if let Err(error) = verify_build_id(&info.build_id) {
        return response(&mut env, Err(error), &[]);
    }
    let (engine, _returned_ptr) = unsafe { adopt_engine_ptr(info.engine_ptr) };
    // 桥接模式的 secrets 归集在 memory .so 对侧，本侧为空——宿主存储模式
    // secrets 恒空；其余模式下桥接响应不做 secrets 脱敏（方案已注明）。
    let memory = MemoryHandle {
        engine,
        vector_enabled: info.vector_enabled,
        secrets: Vec::new(),
    };
    let (attached, response_secrets) = crate::TOKIO_RUNTIME.block_on(attach_locked(
        &handle,
        &instance_id,
        agent_key,
        memory,
        &scope_id,
        config,
        &attachment_id,
    ));
    response(&mut env, attached, &response_secrets)
}

extern "system" fn native_detach(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    attachment_id: JString,
) -> jstring {
    let args = (|| {
        Ok((
            read_string(&mut env, agent_id)?,
            read_string(&mut env, attachment_id)?,
        ))
    })();
    let (instance_id, attachment_id) = match args {
        Ok(args) => args,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return response(
            &mut env,
            Err(config_error("ReActAgent has been destroyed")),
            &[],
        );
    };
    let agent_key = agent_instance_key(&handle);
    let (detached, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let mut agent = handle.lock().await;
        if !is_current_agent(&instance_id, &handle) {
            return (
                Err(config_error("ReActAgent has been destroyed")),
                Vec::new(),
            );
        }
        let mut memory_metadata = metadata(agent_key);
        let secrets = memory_metadata.secrets.clone();
        let value = detach_memory(&mut agent, &attachment_id, &mut memory_metadata).await;
        if value.is_ok()
            && value
                .as_ref()
                .ok()
                .and_then(|value| value["detached"].as_bool())
                == Some(true)
        {
            if let Some(cleanup_id) = memory_metadata.cleanup_id {
                unregister_agent_cleanup(&handle, cleanup_id);
            }
            remove_metadata(agent_key);
        }
        (value, secrets)
    });
    response(&mut env, detached, &secrets)
}

extern "system" fn native_wait_for_memory(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
) -> jstring {
    let instance_id = match read_string(&mut env, agent_id) {
        Ok(value) => value,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return result(
            &mut env,
            &[],
            Err(config_error("ReActAgent has been destroyed")),
        );
    };
    let agent_key = agent_instance_key(&handle);
    let (waited, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let _agent = handle.lock().await;
        if !is_current_agent(&instance_id, &handle) {
            return (
                Err(config_error("ReActAgent has been destroyed")),
                Vec::new(),
            );
        }
        let metadata = metadata(agent_key);
        let secrets = metadata.secrets.clone();
        match metadata.rail {
            Some(rail) => rail.wait_for_memory().await,
            None => {
                return (
                    Ok(serde_json::json!({"status":"ok", "attached":false})),
                    secrets,
                );
            }
        }
        .map(|()| {
            (
                Ok(serde_json::json!({"status":"ok", "attached":true})),
                secrets.clone(),
            )
        })
        .unwrap_or_else(|error| (Err(error), secrets))
    });
    result(&mut env, &secrets, waited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jni_agent_lifecycle::run_agent_cleanups;

    #[tokio::test]
    async fn stale_attachment_cannot_detach_replacement_memory() {
        let mut agent = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(
            "memory-identity",
            "test",
            "test",
        ));
        let mut metadata = MemoryMetadata::default();
        let first_result = attach_memory(
            &mut agent,
            MemoryHandle {
                engine: std::sync::Arc::new(LongTermMemory::new()),
                vector_enabled: false,
                secrets: vec!["old-secret".into()],
            },
            "scope-one",
            AgentMemoryConfig::default(),
            "attachment-one",
            &mut metadata,
        )
        .await
        .unwrap();
        let first_id = first_result["attachment_id"].as_str().unwrap().to_owned();
        let replacement = std::sync::Arc::new(LongTermMemory::new());
        let second_result = attach_memory(
            &mut agent,
            MemoryHandle {
                engine: replacement.clone(),
                vector_enabled: false,
                secrets: vec!["new-secret".into()],
            },
            "scope-two",
            AgentMemoryConfig::default(),
            "attachment-two",
            &mut metadata,
        )
        .await
        .unwrap();
        let second_id = second_result["attachment_id"].as_str().unwrap();
        assert_ne!(first_id, second_id);
        assert_eq!(metadata.secrets, ["new-secret"]);

        let stale = detach_memory(&mut agent, &first_id, &mut metadata)
            .await
            .unwrap();
        assert_eq!(stale["detached"], false);
        assert!(std::sync::Arc::ptr_eq(
            metadata.rail.as_ref().unwrap().engine(),
            &replacement
        ));
        let current = detach_memory(&mut agent, second_id, &mut metadata)
            .await
            .unwrap();
        assert_eq!(current["detached"], true);
        assert!(metadata.rail.is_none());
        assert!(metadata.attachment_id.is_none());
        assert!(metadata.secrets.is_empty());
        assert_eq!(
            detach_memory(&mut agent, second_id, &mut metadata)
                .await
                .unwrap()["detached"],
            false
        );
    }

    #[test]
    fn destroyed_instance_is_rejected_and_cleanup_does_not_touch_reused_id() {
        let id = "react-memory-instance-cleanup-test";
        let first = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(id, "first", "test"));
        let (old_instance_id, old_handle) =
            openjiuwen_core::agents::agent_registry::register_react_agent(id, first)
                .expect("first agent registered");
        let old_key = agent_instance_key(&old_handle);
        assert!(is_current_agent(&old_instance_id, &old_handle));
        store_metadata(
            old_key,
            MemoryMetadata {
                secrets: vec!["old".into()],
                ..MemoryMetadata::default()
            },
        );
        let cleanup_key = old_key;
        let cleanup_id = register_agent_cleanup(&old_handle, move || {
            remove_metadata(cleanup_key);
        });

        let removed = openjiuwen_core::agents::agent_registry::take_react_agent_instance(
            &old_instance_id,
        )
        .expect("first agent removed");
        assert!(Arc::ptr_eq(&removed, &old_handle));
        assert!(!is_current_agent(&old_instance_id, &old_handle));

        let second = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(
            id, "second", "test",
        ));
        let (new_instance_id, new_handle) =
            openjiuwen_core::agents::agent_registry::register_react_agent(id, second)
                .expect("second agent registered");
        let new_key = agent_instance_key(&new_handle);
        store_metadata(
            new_key,
            MemoryMetadata {
                secrets: vec!["new".into()],
                ..MemoryMetadata::default()
            },
        );

        run_agent_cleanups(&removed);
        assert_eq!(metadata(new_key).secrets, ["new"]);
        assert!(metadata(old_key).secrets.is_empty());
        unregister_agent_cleanup(&removed, cleanup_id);
        openjiuwen_core::agents::agent_registry::take_react_agent_instance(&new_instance_id);
        remove_metadata(new_key);
    }

    #[test]
    fn build_id_is_injected_and_well_formed() {
        // 指纹 = <版本>-<os>-<arch>-<hash16>；末段必须是 16 位 hex。
        let parts: Vec<&str> = CORE_BUILD_ID.split('-').collect();
        assert!(parts.len() >= 4, "CORE_BUILD_ID={CORE_BUILD_ID}");
        let digest = parts[parts.len() - 1];
        assert_eq!(digest.len(), 16);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn build_id_mismatch_is_rejected_before_touching_the_pointer() {
        // 自身指纹放行；缺失或任何外来指纹拒绝。
        assert!(verify_build_id(CORE_BUILD_ID).is_ok());
        assert!(verify_build_id("").is_err());
        assert!(verify_build_id("0.1.0-windows-x86_64-deadbeefdeadbeef").is_err());
        assert!(verify_build_id("tampered").is_err());
    }

    #[test]
    fn engine_info_parsing_validates_pointer_and_defaults() {
        let ok = parse_engine_info(
            r#"{"engine_ptr":"123456","vector_enabled":false,"build_id":"b"}"#,
        )
        .unwrap();
        assert_eq!(ok.engine_ptr, 123456);
        assert!(!ok.vector_enabled);
        assert_eq!(ok.build_id, "b");
        // 协议约定 engine_ptr 为十进制字符串：数字形态、零、乱码一律拒绝。
        for bad in [
            r#"{"engine_ptr":123456}"#,
            r#"{"engine_ptr":"0"}"#,
            r#"{"engine_ptr":""}"#,
            r#"{"engine_ptr":"xyz"}"#,
            r#"{"engine_ptr":"-7"}"#,
            "{}",
            "not-json",
            r#"["engine_ptr"]"#,
        ] {
            assert!(parse_engine_info(bad).is_err(), "{bad}");
        }
        // vector_enabled 缺省按 true（与 memory 侧宿主模式恒 true 对齐）。
        let defaults = parse_engine_info(r#"{"engine_ptr":"7"}"#).unwrap();
        assert!(defaults.vector_enabled);
        assert_eq!(defaults.build_id, "");
    }

    #[test]
    fn adopt_engine_ptr_roundtrip_is_count_neutral() {
        let engine = Arc::new(LongTermMemory::new());
        let before = Arc::strong_count(&engine);
        // 模拟 memory .so 侧的借用导出：clone + into_raw（计数 +1）。
        let borrowed = Arc::into_raw(engine.clone()) as usize;
        assert_eq!(Arc::strong_count(&engine), before + 1);
        let (rail_engine, returned) = unsafe { adopt_engine_ptr(borrowed) };
        assert_eq!(returned, borrowed, "归还的必须是与借用相同的指针值");
        assert!(Arc::ptr_eq(&rail_engine, &engine));
        // rail 的 clone 计 +1：净效果仅 rail 持有一份新引用。
        assert_eq!(Arc::strong_count(&engine), before + 2);
        drop(rail_engine);
        assert_eq!(Arc::strong_count(&engine), before + 1, "rail 释放后仅剩在册借用");
        // 模拟 memory .so destroy：释放在册借用（计数 -1）。
        unsafe { drop(Arc::from_raw(borrowed as *const LongTermMemory)) };
        assert_eq!(Arc::strong_count(&engine), before);
    }

    #[tokio::test]
    async fn adopted_engine_reaches_the_rail_unchanged() {
        let engine = Arc::new(LongTermMemory::new());
        let borrowed = Arc::into_raw(engine.clone()) as usize;
        let (rail_engine, returned) = unsafe { adopt_engine_ptr(borrowed) };
        assert_eq!(returned, borrowed);
        // 走 attach 全链路（同 native_attach_with_engine_ptr 的收尾），
        // 验证桥接引用装配后 rail 持有的正是同一引擎。
        let mut agent = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(
            "bridge-engine-rail",
            "test",
            "test",
        ));
        let mut metadata = MemoryMetadata::default();
        attach_memory(
            &mut agent,
            MemoryHandle {
                engine: rail_engine,
                vector_enabled: true,
                secrets: Vec::new(),
            },
            "bridge-scope",
            AgentMemoryConfig::default(),
            "bridge-attachment",
            &mut metadata,
        )
        .await
        .unwrap();
        let rail = metadata.rail.as_ref().unwrap();
        assert!(Arc::ptr_eq(rail.engine(), &engine));
        // 归还在册借用后：engine 测试变量(1) + rail(1)。
        unsafe { drop(Arc::from_raw(borrowed as *const LongTermMemory)) };
        assert_eq!(Arc::strong_count(&engine), 2);
    }
}
