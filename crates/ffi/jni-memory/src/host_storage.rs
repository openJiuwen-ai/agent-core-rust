//! JNI 桥：把 core 的 [`HostMemoryStorage`] 语义契约接到 Java 适配器
//! `com.openjiuwen.memory.MemoryStorageAdapter`（宿主接管存储模式，
//! design：`docs/superpowers/specs/2026-11-13-memory-host-storage-adapter-design.md`）。
//!
//! 生命周期：`createWithStorage` 把 Java 适配器对象提升为 `GlobalRef`，
//! 由 [`JniHostStorage`] 持有；引擎句柄销毁（`destroy`）时随 `Arc` 一起
//! 释放——JNI 全局引用的删除由 `GlobalRef` 的 `Drop` 承担。
//!
//! 线程模型：契约回调发生在引擎的 worker 线程（可能非 JVM 线程），
//! 每次调用先 `attach_current_thread`（已附着线程上是开销极小的查询），
//! 守卫离开作用域自动 detach。回调期间不得切到 UI 线程等待
//! （见接入说明的线程约定）。
//!
//! 错误约定：Java 侧以**抛异常**表示失败；本桥把 pending exception 转
//! `BaseError`（记忆错误带），并保证异常被清除、不再向下游泄漏。

use std::sync::atomic::Ordering;
use std::sync::Arc;

use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jobject, jstring};
use jni::JNIEnv;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term::host_storage::{
    HostMemoryStorage, HostStorageInitRequest, HostStorageWriteBatch,
};
use openjiuwen_core::models::{Model, ModelClientConfig, ModelRequestConfig};
use serde_json::Value;

use crate::agent_memory::{config_error, EmbeddingSettings};
use crate::helpers::{jni_error_json, new_jstring};
use crate::JVM_RAW;

/// Java 适配器接口的回调方法签名（`com.openjiuwen.memory.MemoryStorageAdapter`）。
const ADAPTER_CLASS: &str = "com/openjiuwen/memory/MemoryStorageAdapter";

// ===========================================================================
//  JniHostStorage —— HostMemoryStorage 的 JNI 实现
// ===========================================================================

/// 持有 Java 适配器全局引用的契约实现。`JavaVM` 以裸指针形式取自
/// [`JVM_RAW`]（`JNI_OnLoad` 时存入），每次回调临时构造句柄——jni 0.21
/// 的 `JavaVM::from_raw` 是非拥有包装，可安全重复构造。
pub(crate) struct JniHostStorage {
    vm_ptr: *mut jni::sys::JavaVM,
    adapter: jni::objects::GlobalRef,
}

// 裸指针 + GlobalRef：GlobalRef 自身 Send+Sync；vm_ptr 是进程级单例指针。
unsafe impl Send for JniHostStorage {}
unsafe impl Sync for JniHostStorage {}

impl JniHostStorage {
    /// 把当前 JNIEnv 里的适配器局部引用提升为全局引用。
    pub(crate) fn new(env: &mut JNIEnv, adapter: &JObject) -> Result<Self, BaseError> {
        let vm_ptr = JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(config_error("JVM is not initialized (JNI_OnLoad not run)"));
        }
        let adapter = env
            .new_global_ref(adapter)
            .map_err(|_| config_error("failed to retain the storage adapter reference"))?;
        Ok(Self { vm_ptr, adapter })
    }
}

/// 调用适配器的一个 `String -> String` 方法并取回字符串。
///
/// 任何 Java 异常都转换为 `BaseError` 并清除 pending 状态；签名固定为
/// `(Ljava/lang/String;)Ljava/lang/String;`（read 是双参重载，另见
/// [`call_read`]）。
fn call_adapter(
    env: &mut JNIEnv,
    adapter: &jni::objects::GlobalRef,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Result<Option<String>, BaseError> {
    let method_error = |stage: &str| {
        config_error(format!("storage adapter {name} failed at {stage}"))
    };

    let result = env
        .call_method(adapter.as_obj(), name, sig, args)
        .map_err(|_| method_error("dispatch"))?;

    if env.exception_check().unwrap_or(false) {
        // 异常即失败：清除后归一为契约错误（不泄漏 Java 栈到 Rust 错误面）。
        let _ = env.exception_clear();
        return Err(config_error(format!(
            "storage adapter {name} raised an exception"
        )));
    }

    let taken = result
        .l()
        .map_err(|_| method_error("result conversion"))?;
    if taken.is_null() {
        return Ok(None);
    }
    let taken = JString::from(taken);
    let text = env
        .get_string(&taken)
        .map_err(|_| method_error("result string"))?;
    Ok(Some(text.into()))
}

impl HostMemoryStorage for JniHostStorage {
    fn initialize(&self, request: &HostStorageInitRequest) -> Result<(), BaseError> {
        let vm = unsafe { jni::JavaVM::from_raw(self.vm_ptr) }
            .map_err(|_| config_error("JVM handle is invalid"))?;
        let mut env = vm
            .attach_current_thread()
            .map_err(|_| config_error("failed to attach the JVM thread"))?;

        let payload = serde_json::to_string(request)
            .map_err(|_| config_error("failed to serialize the init request"))?;
        let payload = env
            .new_string(payload)
            .map_err(|_| config_error("failed to build the init request string"))?;

        call_adapter(
            &mut env,
            &self.adapter,
            "initialize",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&JObject::from(payload))],
        )?;
        Ok(())
    }

    fn read(&self, operation: &str, payload: &Value) -> Result<Value, BaseError> {
        let vm = unsafe { jni::JavaVM::from_raw(self.vm_ptr) }
            .map_err(|_| config_error("JVM handle is invalid"))?;
        let mut env = vm
            .attach_current_thread()
            .map_err(|_| config_error("failed to attach the JVM thread"))?;

        let operation = env
            .new_string(operation)
            .map_err(|_| config_error("failed to build the operation string"))?;
        let payload_text = serde_json::to_string(payload)
            .map_err(|_| config_error("failed to serialize the read request"))?;
        let payload = env
            .new_string(payload_text)
            .map_err(|_| config_error("failed to build the payload string"))?;

        let response = call_adapter(
            &mut env,
            &self.adapter,
            "read",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[
                JValue::Object(&JObject::from(operation)),
                JValue::Object(&JObject::from(payload)),
            ],
        )?
        .ok_or_else(|| config_error("storage adapter read returned null"))?;

        serde_json::from_str(&response)
            .map_err(|_| config_error("storage adapter read returned invalid JSON"))
    }

    fn commit(&self, batch: &HostStorageWriteBatch) -> Result<(), BaseError> {
        let vm = unsafe { jni::JavaVM::from_raw(self.vm_ptr) }
            .map_err(|_| config_error("JVM handle is invalid"))?;
        let mut env = vm
            .attach_current_thread()
            .map_err(|_| config_error("failed to attach the JVM thread"))?;

        let batch_text = serde_json::to_string(batch)
            .map_err(|_| config_error("failed to serialize the write batch"))?;
        let batch = env
            .new_string(batch_text)
            .map_err(|_| config_error("failed to build the batch string"))?;

        call_adapter(
            &mut env,
            &self.adapter,
            "commit",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&JObject::from(batch))],
        )?;
        Ok(())
    }
}

// ===========================================================================
//  createWithStorage —— 宿主模式引擎构造入口
// ===========================================================================

/// `createWithStorage` 的 options JSON（`MemoryStorageOptions` 序列化形态）。
///
/// ```json
/// {
///   "allow_create_tables": false,
///   "embedding": { "model_name": "...", "base_url": "...", "api_key": "...", "dimension": 1024 }
/// }
/// ```
///
/// `embedding` 可选：缺省时为纯变量/消息模式（无向量检索），与默认
/// SQLite 模式的语义一致。
#[derive(serde::Deserialize)]
pub(crate) struct HostModeOptions {
    #[serde(default)]
    pub(crate) allow_create_tables: bool,
    #[serde(default)]
    pub(crate) embedding: Option<EmbeddingSettings>,
}

/// 构造宿主模式引擎并注册句柄。任何一个阶段失败都保证：
/// Java 侧异常已清除、引擎未注册（失败不占句柄表）。
pub(crate) fn create_with_storage(
    env: &mut JNIEnv,
    client_raw: &str,
    request_raw: &str,
    options_raw: &str,
    adapter: &JObject,
) -> Result<Value, BaseError> {
    let client: ModelClientConfig = serde_json::from_str(client_raw)
        .map_err(|_| config_error("Invalid memory model client JSON"))?;
    let request: ModelRequestConfig = serde_json::from_str(request_raw)
        .map_err(|_| config_error("Invalid memory model request JSON"))?;
    let options: HostModeOptions = serde_json::from_str(options_raw)
        .map_err(|_| config_error("Invalid storage options JSON"))?;
    if let Some(embedding) = &options.embedding {
        if embedding.model_name.trim().is_empty()
            || embedding.base_url.trim().is_empty()
            || embedding.dimension <= 0
        {
            return Err(config_error(
                "Storage embedding requires model_name, base_url and a positive dimension",
            ));
        }
    }

    // 引擎构造期间持全局引用；失败时随栈释放，不留悬挂全局。
    let storage = Arc::new(JniHostStorage::new(env, adapter)?);

    let model = Model::new(client, Some(request))?;
    let embedding = match &options.embedding {
        Some(settings) => Some(build_embedding(settings)?),
        None => None,
    };

    let engine = crate::TOKIO_RUNTIME.block_on(
        openjiuwen_core::memory::long_term::host_storage::with_host_storage(
            storage,
            options.allow_create_tables,
            model,
            embedding,
        ),
    )?;

    let memory_id = crate::long_term_memory::register_engine(Arc::new(engine))?;
    Ok(serde_json::json!({ "status": "ok", "memory_id": memory_id }))
}

/// HTTP embedding 客户端（宿主模式与默认模式同一实现，`store-net`）。
fn build_embedding(
    settings: &EmbeddingSettings,
) -> Result<Arc<dyn openjiuwen_core::store::Embedding>, BaseError> {
    let config = openjiuwen_core::store::EmbeddingConfig {
        model_name: settings.model_name.clone(),
        base_url: settings.base_url.clone(),
        api_key: settings.api_key.clone(),
    };
    let embedding = openjiuwen_core::store::OpenAiCompatibleEmbedding::new(&config)
        .with_dimension(settings.dimension);
    Ok(Arc::new(embedding))
}

/// `JniLongTermMemory.createWithStorage` 的 native 入口。
// 安全性：`extern "system"` + JNIEnv 生命周期由 JVM 保证；adapter 局部引用
// 仅在本调用内使用，`JniHostStorage::new` 提升后即不再依赖它。
pub(crate) extern "system" fn native_create_with_storage(
    mut env: JNIEnv,
    _class: JClass,
    client: JString,
    request: JString,
    options: JString,
    adapter: JObject,
) -> jstring {
    let result = (|| {
        if adapter.is_null() {
            return Err(config_error("The storage adapter must not be null"));
        }
        let read_arg = |env: &mut JNIEnv, value: &JString| -> Result<String, BaseError> {
            if value.is_null() {
                return Err(config_error("Storage arguments must not be null"));
            }
            env.get_string(value)
                .map(|value| value.into())
                .map_err(|_| config_error("Invalid storage argument string"))
        };
        let client = read_arg(&mut env, &client)?;
        let request = read_arg(&mut env, &request)?;
        let options = read_arg(&mut env, &options)?;
        let _ = ADAPTER_CLASS; // 仅作文档锚点：注册面见 long_term_memory.rs
        create_with_storage(&mut env, &client, &request, &options, &adapter)
    })();
    match result {
        Ok(value) => new_jstring(&mut env, &value.to_string()),
        Err(error) => jni_error_json(&mut env, &error.message(), error.code()),
    }
}

/// 向 `JniLongTermMemory` 注册宿主模式入口。与旧三方法同表注册；
/// Java 类缺方法时 JNI 会在首次调用报 `UnsatisfiedLinkError`（注册期不炸）。
pub(crate) fn register_host_storage_methods(env: &mut JNIEnv) {
    use jni::NativeMethod;
    let methods = [NativeMethod {
        name: "createWithStorage".into(),
        sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Lcom/openjiuwen/memory/MemoryStorageAdapter;)Ljava/lang/String;".into(),
        fn_ptr: native_create_with_storage as *mut std::ffi::c_void,
    }];
    if let Err(error) = env.register_native_methods(
        "com/openjiuwen/memory/JniLongTermMemory",
        &methods,
    ) {
        let _ = env.exception_clear();
        log::warn!("createWithStorage unavailable: {error}");
    }
}

/// 供 `long_term_memory.rs` 注册表使用的重导出（保持注册入口集中）。
pub(crate) use native_create_with_storage as create_with_storage_entry;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_json_accepts_minimal_and_full_forms() {
        let minimal: HostModeOptions =
            serde_json::from_str("{}").expect("minimal options");
        assert!(!minimal.allow_create_tables);
        assert!(minimal.embedding.is_none());

        let full: HostModeOptions = serde_json::from_str(
            r#"{
                "allow_create_tables": true,
                "embedding": {"model_name": "m", "base_url": "https://e", "api_key": "k", "dimension": 8}
            }"#,
        )
        .expect("full options");
        assert!(full.allow_create_tables);
        let embedding = full.embedding.expect("embedding");
        assert_eq!(embedding.dimension, 8);
    }

    #[test]
    fn adapter_class_name_is_pinned() {
        // 契约锚点：Java 接口的类路径变化属于破坏性变更，此断言守住拼写。
        assert_eq!(ADAPTER_CLASS, "com/openjiuwen/memory/MemoryStorageAdapter");
    }
}
