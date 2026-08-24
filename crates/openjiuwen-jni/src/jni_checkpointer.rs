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
//! Threading: same pattern as `JniCallbackTool` — `block_in_place` +
//! `attach_current_thread_permanently`, because the tokio worker calling
//! `save/recover` is not a JNI thread.

use std::sync::Arc;

use async_trait::async_trait;
use jni::objects::{JString, JValue};
use jni::JNIEnv;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::session::checkpointer::{Checkpointer, SessionSnapshot};

/// Checkpointer backed by a Java `BaseKVStore` held via a `GlobalRef`.
///
/// Constructed once when the Java host calls `setDefaultCheckpointer(kvStore)`
/// (see `native_set_default_checkpointer`); installed as the process-global
/// default so every `Session::new` picks it up.
pub struct JniKvStoreCheckpointer {
    /// Global reference to the Java `BaseKVStore` instance.
    kvstore_ref: Arc<jni::objects::GlobalRef>,
}

impl JniKvStoreCheckpointer {
    pub fn new(kvstore_ref: jni::objects::GlobalRef) -> Self {
        Self {
            kvstore_ref: Arc::new(kvstore_ref),
        }
    }
}

/// Attach to the JVM and run a closure with a JNIEnv.
///
/// Shared by save/recover/clear. Returns a BaseError on attach failure so the
/// ReAct loop's save warning fires (a failed save must not crash the loop).
fn with_jni_env<R>(
    kvstore_ref: &jni::objects::GlobalRef,
    f: impl FnOnce(&mut JNIEnv, &jni::objects::GlobalRef) -> Result<R, BaseError>,
) -> Result<R, BaseError> {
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
            .attach_current_thread_permanently()
            .map_err(|e| build_error(StatusCode::SessionError, format!("attach JVM: {e}")))?;
        f(&mut env, kvstore_ref)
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

        let kv_ref = self.kvstore_ref.clone();
        with_jni_env(kv_ref.as_ref(), |env, kv| {
            let j_key = env.new_string(&key).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string key: {e}"))
            })?;
            let j_val = env.new_string(&value_json).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string val: {e}"))
            })?;
            // BaseKVStore.set(String key, Object value) — pass the JSON string
            // as the Object arg (String is an Object).
            env.call_method(
                kv,
                "set",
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
        let kv_ref = self.kvstore_ref.clone();

        let value_json_opt: Option<String> = with_jni_env(kv_ref.as_ref(), |env, kv| {
            let j_key = env.new_string(&key).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string key: {e}"))
            })?;
            // BaseKVStore.get(String key) → Object (the stored String, or null)
            let result = env
                .call_method(
                    kv,
                    "get",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&j_key.into())],
                )
                .map_err(|e| build_error(StatusCode::SessionError, format!("kvstore.get: {e}")))?;

            let obj = match result.l() {
                Ok(o) => o,
                Err(_) => return Ok(None),
            };
            // null → no prior snapshot
            if obj.is_null() {
                return Ok(None);
            }
            // The stored value is a String (we stored a JSON string). Cast & read.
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
        let kv_ref = self.kvstore_ref.clone();
        with_jni_env(kv_ref.as_ref(), |env, kv| {
            let j_key = env.new_string(&key).map_err(|e| {
                build_error(StatusCode::SessionError, format!("new_string key: {e}"))
            })?;
            // BaseKVStore.delete(String key)
            env.call_method(
                kv,
                "delete",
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
/// `openjiuwen_core::session::checkpointer::set_default_checkpointer`.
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
    openjiuwen_core::session::checkpointer::set_default_checkpointer(std::sync::Arc::new(cp));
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
