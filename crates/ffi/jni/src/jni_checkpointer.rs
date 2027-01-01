//! JniKvStoreCheckpointer — bridges a Java `BaseKVStore` (e.g. `SqliteKVStore`)
//! into a Rust `Checkpointer`.
//!
//! The Java side passes a `BaseKVStore` instance to Rust via JNI; Rust holds a
//! `GlobalRef` to it and calls `set/get/delete` (synchronous, Java-side) from
//! `Checkpointer::save/recover/clear`.
//!
//! Serialization: Rust serializes `SessionSnapshot` to a JSON string and
//! passes it as the `value` arg to Java `set(key, value)`. Java `SqliteKVStore`
//! wraps it with its Jackson-tagged layer on the way to sqlite; `get` returns
//! the String back, which Rust deserializes into `SessionSnapshot`. Two
//! layers of wrapping, but reuses the existing Java KV store verbatim.
//!
//! 与 `JniCallbackTool` 一致，将 Tokio 工作线程作为守护线程挂接到 JVM，
//! 避免常驻线程在检查点回调结束后阻止 JVM 退出。

use async_trait::async_trait;
use jni::objects::{JString, JValue};
use jni::JNIEnv;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::store::checkpoint::{Checkpointer, SessionSnapshot};

/// 进程默认存储调用 BaseKVStore，实例专用存储调用 Checkpointer，快照编码保持一致。
pub struct JniKvStoreCheckpointer {
    kvstore_ref: jni::objects::GlobalRef,
    save_method: &'static str,
    recover_method: &'static str,
    clear_method: &'static str,
}

impl JniKvStoreCheckpointer {
    /// 持有宿主存储的全局引用，直到检查点后端释放。
    pub fn new(kvstore_ref: jni::objects::GlobalRef) -> Self {
        Self {
            kvstore_ref,
            save_method: "set",
            recover_method: "get",
            clear_method: "delete",
        }
    }

    /// 相同的 Java 对象必须共享 Rust 存储身份，避免两个实例同时覆盖同一会话。
    /// 仅弱引用参与去重，不改变进程默认存储，也不延长宿主对象的生命周期。
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    pub(crate) fn for_agent(
        env: &mut JNIEnv,
        store: &jni::objects::JObject,
    ) -> jni::errors::Result<std::sync::Arc<Self>> {
        use std::sync::{Arc, Mutex, Weak};
        static STORES: Mutex<Vec<Weak<JniKvStoreCheckpointer>>> = Mutex::new(Vec::new());
        let mut stores = STORES.lock().unwrap_or_else(|e| e.into_inner());
        stores.retain(|item| item.strong_count() != 0);
        for other in stores.iter().filter_map(Weak::upgrade) {
            if env.is_same_object(other.kvstore_ref.as_obj(), store)? {
                return Ok(other);
            }
        }
        let adapter = Arc::new(Self {
            kvstore_ref: env.new_global_ref(store)?,
            save_method: "save",
            recover_method: "recover",
            clear_method: "clear",
        });
        stores.push(Arc::downgrade(&adapter));
        Ok(adapter)
    }
}

/// Attach to the JVM and run a closure with a JNIEnv.
///
/// Shared by save/recover/clear. Returns a BaseError on attach failure so the
/// ReAct loop's save warning fires (a failed save must not crash the loop).
fn with_jni_env<R>(f: impl FnOnce(&mut JNIEnv) -> Result<R, BaseError>) -> Result<R, BaseError> {
    tokio::task::block_in_place(|| {
        let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(build_error(
                StatusCode::SessionError,
                "JVM not initialized (JniKvStoreCheckpointer)",
            ));
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
            build_error(StatusCode::SessionError, format!("reconstruct JavaVM: {e}"))
        })?;
        let mut env = vm
            .attach_current_thread_as_daemon()
            .map_err(|e| build_error(StatusCode::SessionError, format!("attach JVM: {e}")))?;
        // 检查点可能在同一个常驻线程上连续读写。及时回收局部引用，并将宿主异常
        // 转成检查点错误，避免带着待处理异常继续发起下一次 JNI 调用。
        let result = crate::helpers::run_in_local_frame(&mut env, StatusCode::SessionError, f);
        if result.is_err() {
            let _ = env.exception_clear();
        }
        result
    })
}

#[async_trait]
impl Checkpointer for JniKvStoreCheckpointer {
    async fn save(&self, session_id: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError> {
        let key = session_id.to_string();
        // Serialize snapshot to JSON; Java set() stores it (wrapped by its own
        // Jackson layer inside SqliteKVStore).
        let value_json = serde_json::to_string(snapshot).map_err(|e| {
            build_error(StatusCode::SessionError, format!("snapshot serialize: {e}"))
        })?;

        with_jni_env(|env| {
            let j_key = env.new_string(&key).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string key: {e}"))
            })?;
            let j_val = env.new_string(&value_json).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string val: {e}"))
            })?;
            // 两种 Java 端口都以字符串保存同一份 JSON 快照。
            env.call_method(
                self.kvstore_ref.as_obj(),
                self.save_method,
                "(Ljava/lang/String;Ljava/lang/Object;)V",
                &[JValue::Object(&j_key.into()), JValue::Object(&j_val.into())],
            )
            .map_err(|e| build_error(StatusCode::SessionError, format!("kvstore.set: {e}")))?;
            log::debug!(
                "JniKvStoreCheckpointer.save: session={} messages={}",
                key,
                snapshot.messages.len()
            );
            Ok(())
        })
    }

    async fn recover(&self, session_id: &str) -> Result<Option<SessionSnapshot>, BaseError> {
        let key = session_id.to_string();
        let value_json_opt: Option<String> = with_jni_env(|env| {
            let j_key = env.new_string(&key).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string key: {e}"))
            })?;
            // null 代表尚无检查点。
            let result = env
                .call_method(
                    self.kvstore_ref.as_obj(),
                    self.recover_method,
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&j_key.into())],
                )
                .map_err(|e| build_error(StatusCode::SessionError, format!("kvstore.get: {e}")))?;

            let obj = result.l().map_err(|e| {
                build_error(StatusCode::SessionError, format!("checkpoint result: {e}"))
            })?;
            // null → no prior snapshot
            if obj.is_null() {
                return Ok(None);
            }
            if !env.is_instance_of(&obj, "java/lang/String").map_err(|e| {
                build_error(StatusCode::SessionError, format!("checkpoint type: {e}"))
            })? {
                return Err(build_error(
                    StatusCode::SessionError,
                    "checkpoint must be a JSON string",
                ));
            }
            let jstr: JString = obj.into();
            let s: String = env
                .get_string(&jstr)
                .map(|s| s.into())
                .map_err(|e| build_error(StatusCode::SessionError, format!("get_string: {e}")))?;
            Ok(Some(s))
        })?;

        match value_json_opt {
            None => {
                log::debug!(
                    "JniKvStoreCheckpointer.recover: session={} (no prior snapshot)",
                    key
                );
                Ok(None)
            }
            Some(json) => {
                let snap: SessionSnapshot = serde_json::from_str(&json).map_err(|e| {
                    build_error(
                        StatusCode::SessionError,
                        format!("snapshot deserialize for session {}: {e}", key),
                    )
                })?;
                log::debug!(
                    "JniKvStoreCheckpointer.recover: session={} messages={}",
                    key,
                    snap.messages.len()
                );
                Ok(Some(snap))
            }
        }
    }

    async fn clear(&self, session_id: &str) -> Result<(), BaseError> {
        let key = session_id.to_string();
        with_jni_env(|env| {
            let j_key = env.new_string(&key).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string key: {e}"))
            })?;
            env.call_method(
                self.kvstore_ref.as_obj(),
                self.clear_method,
                "(Ljava/lang/String;)V",
                &[JValue::Object(&j_key.into())],
            )
            .map_err(|e| build_error(StatusCode::SessionError, format!("kvstore.delete: {e}")))?;
            log::debug!("JniKvStoreCheckpointer.clear: session={}", key);
            Ok(())
        })
    }
}

// ---------------------------------------------------------------------------
// Native method: JniCheckpointer.setDefault(BaseKVStore kvStore)
// ---------------------------------------------------------------------------

const CLASS_PATH: &str = "com/openjiuwen/jni/JniCheckpointer";

/// Java-visible static native: `setDefault(BaseKVStore kvStore)`.
///
/// Wraps the Java KV store in a `GlobalRef`, builds a `JniKvStoreCheckpointer`,
/// and installs it as the process-global default via
/// `openjiuwen_core::store::checkpoint::set_default_checkpointer`.
/// Every subsequent `Session::new` picks it up automatically.
///
/// Signature: `(Lcom/openjiuwen/spi/store/BaseKVStore;)V`
#[no_mangle]
pub extern "system" fn native_set_default_checkpointer(
    mut env: JNIEnv,
    _class: jni::objects::JClass,
    kvstore: jni::objects::JObject,
) {
    if kvstore.is_null() {
        log::warn!("JniCheckpointer.setDefault: kvStore is null, skipping");
        return;
    }
    let global_ref = match env.new_global_ref(&kvstore) {
        Ok(g) => g,
        Err(e) => {
            log::error!("JniCheckpointer.setDefault: new_global_ref failed: {}", e);
            return;
        }
    };
    let cp = JniKvStoreCheckpointer::new(global_ref);
    openjiuwen_core::store::checkpoint::set_default_checkpointer(std::sync::Arc::new(cp));
    log::info!("JniCheckpointer.setDefault: checkpointer installed");
}

/// Register JniCheckpointer native methods — called from JNI_OnLoad.
pub fn register_checkpointer_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeSetDefault"),
        sig: jni::strings::JNIString::from("(Lcom/openjiuwen/spi/store/BaseKVStore;)V"),
        fn_ptr: native_set_default_checkpointer as *mut std::ffi::c_void,
    }];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!("Failed to register JniCheckpointer native methods: {}", e)
        });
}
