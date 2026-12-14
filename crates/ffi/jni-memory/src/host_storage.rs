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
use jni::sys::jstring;
use jni::JNIEnv;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term_memory_lite::{
    FastPathConfig, HostMemoryStorage, HostStorageInitRequest, HostStorageWriteBatch,
};
use openjiuwen_core::store::RuntimePinnedEmbedding;
use serde_json::Value;

use crate::agent_memory::config_error;
use crate::helpers::{jni_error_json, new_jstring};
use crate::JVM_RAW;

/// **不可用**（HTTP embedding 需 store-net，不在本 AAR 面）：保留字段仅为
/// 给出明确拒绝信息，引导宿主改用 `host_embedding` 回调；字段只参与反序列化、
/// 不读取，故放行 `dead_code`。
#[allow(dead_code)]
#[derive(serde::Deserialize)]
pub(crate) struct EmbeddingSettings {
    pub(crate) model_name: String,
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    pub(crate) dimension: i64,
}

/// 宿主侧 embedding（本 AAR 的 `JniEmbeddingProvider`）回调配置。
#[derive(serde::Deserialize)]
pub(crate) struct HostEmbeddingSettings {
    pub(crate) provider_id: String,
}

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
    let method_error =
        |stage: &str| config_error(format!("storage adapter {name} failed at {stage}"));

    let result = match env.call_method(adapter.as_obj(), name, sig, args) {
        Ok(result) => result,
        Err(error) => {
            // 清理 Java pending exception，避免它影响同一线程后续的宿主回调。
            let _ = env.exception_clear();
            if matches!(error, jni::errors::Error::JavaException) {
                return Err(config_error(format!(
                    "storage adapter {name} raised an exception"
                )));
            }
            return Err(method_error("dispatch"));
        }
    };

    if env.exception_check().unwrap_or(false) {
        // 异常即失败：清除后归一为契约错误（不泄漏 Java 栈到 Rust 错误面）。
        let _ = env.exception_clear();
        return Err(config_error(format!(
            "storage adapter {name} raised an exception"
        )));
    }

    let taken = result
        .l()
        .inspect_err(|_| {
            let _ = env.exception_clear();
        })
        .map_err(|_| method_error("result conversion"))?;
    if taken.is_null() {
        return Ok(None);
    }
    let taken = JString::from(taken);
    let text = env
        .get_string(&taken)
        .inspect_err(|_| {
            let _ = env.exception_clear();
        })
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

        let is_record_query = operation == "memory_records_query";
        let operation = env
            .new_string(operation)
            .map_err(|_| config_error("failed to build the operation string"))?;
        let payload_text = serde_json::to_string(payload)
            .map_err(|_| config_error("failed to serialize the read request"))?;
        if is_record_query {
            crate::diagnostics::info("storage.query.input", || payload_text.clone());
        }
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

        if is_record_query {
            crate::diagnostics::info("storage.query.output", || response.clone());
        }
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
        if batch.write_context.is_some() {
            crate::diagnostics::info("storage.commit.input", || batch_text.clone());
        }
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
///   "host_embedding": { "provider_id": "..." },
///   "fast_path": { "directive_gated": true, "kv_write_fast_path": true, "dictionary": { ... } }
/// }
/// ```
///
/// `host_embedding` 可选：缺省时向量召回路关闭（K-V 直查仍可用），指向本
/// AAR `JniEmbeddingProvider` 注册的端侧回调（与宿主存储模式共用同一张
/// 注册表）。`embedding`（HTTP 向量）需 store-net——不在本 AAR 面，配置被
/// 明确拒绝。`fast_path` 为 K-V 规则快链路配置（lite 写入的唯一产出路，
/// 缺省时 `write` 为 no-op）。
#[derive(serde::Deserialize)]
pub(crate) struct HostModeOptions {
    #[serde(default)]
    pub(crate) allow_create_tables: bool,
    /// **不可用**（需 store-net，不在面）：保留字段仅为给出明确拒绝信息。
    #[serde(default)]
    pub(crate) embedding: Option<EmbeddingSettings>,
    #[serde(default)]
    pub(crate) host_embedding: Option<HostEmbeddingSettings>,
    #[serde(default)]
    pub(crate) fast_path: Option<FastPathConfig>,
}

fn parse_options(raw: &str) -> Result<HostModeOptions, BaseError> {
    // 直接解析保留重复字段校验，只为词典构建 Value 子树。
    serde_json::from_str(raw).map_err(|_| config_error("Invalid storage options JSON"))
}

/// 构造 lite 引擎并注册句柄。任何一个阶段失败都保证：
/// Java 侧异常已清除、引擎未注册（失败不占句柄表）。
///
/// 0.2.0（lite 切换）：不再接收模型配置（write 只走规则快链路，零模型）；
/// 引擎构造 = 宿主存储握手 + 快链路词典装配 + （有 embedding 回调时）
/// 从宿主表全量重建句子向量索引。
pub(crate) fn create_with_storage(
    env: &mut JNIEnv,
    options_raw: &str,
    adapter: &JObject,
) -> Result<Value, BaseError> {
    let options = parse_options(options_raw)?;
    validate_options(&options)?;

    // 引擎构造期间持全局引用；失败时随栈释放，不留悬挂全局。
    let storage = Arc::new(JniHostStorage::new(env, adapter)?);

    // 跨 .so 双 tokio 桥：embedding 的钉扎依赖 Handle::try_current 取
    // 归属 runtime 句柄，必须在 block_on 上下文内创建——从 block_on 之外
    // 移入闭包，绝不能先构造再进（那样钉到的是空句柄上下文）。
    let engine = crate::TOKIO_RUNTIME.block_on(async {
        let embedding = resolve_options_embedding(&options)?
            .map(RuntimePinnedEmbedding::new)
            .transpose()?
            .map(|pinned| Arc::new(pinned) as Arc<dyn openjiuwen_core::store::Embedding>);
        let mut builder =
            openjiuwen_core::memory::long_term_memory_lite::LongTermMemoryLite::builder()
                .storage(storage, options.allow_create_tables);
        if let Some(embedding) = embedding {
            builder = builder.embedding(embedding);
        }
        if let Some(fast_path) = options.fast_path.clone() {
            builder = builder.fast_path(fast_path);
        }
        builder.build().await
    })?;
    let secrets = Vec::new();

    let memory_id = crate::long_term_memory::register_engine(Arc::new(engine), secrets)?;
    Ok(serde_json::json!({ "status": "ok", "memory_id": memory_id }))
}

/// options 的向量配置校验：唯一通道是宿主回调（store-net 已出面）。
fn validate_options(options: &HostModeOptions) -> Result<(), BaseError> {
    if options.embedding.is_some() {
        return Err(config_error(
            "HTTP embedding (store-net) is not compiled into this AAR; \
             use host_embedding via JniEmbeddingProvider",
        ));
    }
    if let Some(host) = &options.host_embedding {
        if host.provider_id.trim().is_empty() {
            return Err(config_error(
                "memory host_embedding requires non-empty provider_id",
            ));
        }
    }
    Ok(())
}

/// options 的向量配置解析：宿主回调是唯一通道（HTTP 配置已被 validate 拒绝）。
fn resolve_options_embedding(
    options: &HostModeOptions,
) -> Result<Option<Arc<dyn openjiuwen_core::store::Embedding>>, BaseError> {
    if let Some(host) = &options.host_embedding {
        return Ok(Some(crate::host_embedding::resolve(
            host.provider_id.trim(),
        )?));
    }
    Ok(None)
}

/// `JniLongTermMemoryLite.createWithStorage` 的 native 入口。
// 安全性：`extern "system"` + JNIEnv 生命周期由 JVM 保证；adapter 局部引用
// 仅在本调用内使用，`JniHostStorage::new` 提升后即不再依赖它。
pub(crate) extern "system" fn native_create_with_storage(
    mut env: JNIEnv,
    _class: JClass,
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
        let options = read_arg(&mut env, &options)?;
        let _ = ADAPTER_CLASS; // 仅作文档锚点：注册面见 long_term_memory.rs
        create_with_storage(&mut env, &options, &adapter)
    })();
    match result {
        Ok(value) => new_jstring(&mut env, &value.to_string()),
        Err(error) => jni_error_json(&mut env, &error.message(), error.code()),
    }
}

/// 向 `JniLongTermMemoryLite` 注册宿主模式入口。其余方法与类注册同表；
/// Java 类缺方法时 JNI 会在首次调用报 `UnsatisfiedLinkError`（注册期不炸）。
pub(crate) fn register_host_storage_methods(env: &mut JNIEnv) {
    use jni::NativeMethod;
    let methods = [NativeMethod {
        name: "createWithStorage".into(),
        sig: "(Ljava/lang/String;Lcom/openjiuwen/memory/MemoryStorageAdapter;)Ljava/lang/String;"
            .into(),
        fn_ptr: native_create_with_storage as *mut std::ffi::c_void,
    }];
    if let Err(error) =
        env.register_native_methods("com/openjiuwen/memory/JniLongTermMemoryLite", &methods)
    {
        let _ = env.exception_clear();
        log::warn!("createWithStorage unavailable: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_json_accepts_minimal_and_full_forms() {
        let minimal: HostModeOptions = serde_json::from_str("{}").expect("minimal options");
        assert!(!minimal.allow_create_tables);
        assert!(minimal.embedding.is_none());

        let full: HostModeOptions = serde_json::from_str(
            r#"{
                "allow_create_tables": true,
                "host_embedding": {"provider_id": "demo-embedding"}
            }"#,
        )
        .expect("full options");
        assert!(full.allow_create_tables);
        assert!(validate_options(&full).is_ok());
    }

    #[test]
    fn options_json_preserves_fast_path_shapes_and_errors() {
        for raw in ["{}", r#"{"fast_path":null}"#] {
            assert!(parse_options(raw).unwrap().fast_path.is_none());
        }
        for raw in [
            r#"{"fast_path":{}}"#,
            r#"{"fast_path":{"dictionary":null}}"#,
        ] {
            assert!(parse_options(raw)
                .unwrap()
                .fast_path
                .unwrap()
                .dictionary
                .is_none());
        }
        let options = parse_options(
            r#"{"fast_path":[true,true,null,
                {"dictionary":[{"key":"氛围灯颜色","type":"enum","values":["红"]}]}]}"#,
        )
        .unwrap();
        let dictionary = options.fast_path.unwrap().dictionary.expect("dictionary");
        let value = serde_json::to_value(dictionary).expect("serialize dictionary");
        assert_eq!(value["dictionary"][0]["key"], "氛围灯颜色");
        for raw in [
            r#"{"fast_path":null,"fast_path":null}"#,
            r#"{"fast_path":{"dictionary":null,"dictionary":null}}"#,
            r#"{"fast_path":{"dictionary":{"dictionary":[]}}}"#,
        ] {
            let error = parse_options(raw).err().expect("invalid options");
            assert_eq!(error.code(), 188000);
            assert_eq!(error.message(), "Invalid storage options JSON");
        }
    }

    #[test]
    fn options_json_rejects_http_embedding() {
        // store-net 已随商用窄面出图：HTTP embedding 配置被明确拒绝。
        let options: HostModeOptions = serde_json::from_str(
            r#"{
                "embedding": {"model_name": "m", "base_url": "https://e", "api_key": "k", "dimension": 8}
            }"#,
        )
        .expect("http embedding options");
        let error = validate_options(&options).err().expect("rejected");
        assert!(error.message().contains("host_embedding"));
    }

    #[test]
    fn options_json_accepts_host_embedding_form() {
        let options: HostModeOptions = serde_json::from_str(
            r#"{
                "allow_create_tables": false,
                "host_embedding": {"provider_id": "demo-embedding"}
            }"#,
        )
        .expect("host embedding options");
        assert!(!options.allow_create_tables);
        assert!(options.embedding.is_none());
        assert!(validate_options(&options).is_ok());
        // 解析须能走到注册表：未注册的 id 报 ConfigError 而不是静默无向量。
        let error = match resolve_options_embedding(&options) {
            Err(error) => error,
            // `dyn Embedding` 不实现 Debug，成功分支在这里只证明注册表可达，
            // 但本测试环境没有 JVM，注册表恒为空，走不到 Ok。
            Ok(_) => panic!("unregistered provider resolved without a JVM registry"),
        };
        assert!(error.message().contains("not registered"));
    }

    #[test]
    fn options_reject_conflicting_or_blank_vector_configuration() {
        let both: HostModeOptions = serde_json::from_str(
            r#"{
                "embedding": {"model_name": "m", "base_url": "https://e", "dimension": 8},
                "host_embedding": {"provider_id": "demo-embedding"}
            }"#,
        )
        .expect("conflicting options");
        assert!(validate_options(&both).is_err());

        let blank: HostModeOptions =
            serde_json::from_str(r#"{"host_embedding": {"provider_id": "  "}}"#)
                .expect("blank host options");
        assert!(validate_options(&blank).is_err());
    }

    #[test]
    fn adapter_class_name_is_pinned() {
        // 契约锚点：Java 接口的类路径变化属于破坏性变更，此断言守住拼写。
        assert_eq!(ADAPTER_CLASS, "com/openjiuwen/memory/MemoryStorageAdapter");
    }
}
