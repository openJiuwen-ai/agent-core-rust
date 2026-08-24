//! JNI bridge for the KV store surface (`com/openjiuwen/jni/JniRedisStore`).
//!
//! Backs the Java `RedisStore` (and any `BaseKVStore` consumer) with a Rust
//! `InProcessRedisClient` - the map-backed in-memory store that mirrors Java's
//! `UrlBackedRedisClient` / `InMemoryKVStore`. The behavioral core (TTL/expiry,
//! prefix scan, batch chunking, exclusive set) lives in Rust; Java is a thin
//! delegation shell (core rule: Rust implements behavior, Java is thin glue).
//!
//! Registry-id model: `nativeCreate` returns a process-unique id; Rust keeps an
//! `Arc<InProcessRedisClient>` in `KV_REGISTRY`. Each KV op takes that id.
//!
//! Value crossing: Java values are `Object`; both sides serialize to JSON. Rust
//! converts JSON <-> `RedisValue` manually (`RedisValue` does not derive serde).
//! Real-Redis client wiring (Jedis/Lettuce) is a deferred gap (3e) - not on the
//! 3d-5 smoke or 3d-6 SystemAgent path (RedisStore backs A2A task stores only).
//! `pipeline()` is likewise deferred (throws on the Java side).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;
use serde_json::Value;

use openjiuwen_core::extension::store::kv::base::BaseKVStore;
use openjiuwen_core::extension::store::kv::in_process::InProcessRedisClient;
use openjiuwen_core::extension::store::kv::value::RedisValue;

use crate::helpers::{extract_jstring, new_jstring};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniRedisStore";

static HANDLE_COUNTER: AtomicU64 = AtomicU64::new(1);

lazy_static::lazy_static! {
    static ref KV_REGISTRY: Arc<Mutex<HashMap<String, Arc<InProcessRedisClient>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

fn lookup(handle: &str) -> Option<Arc<InProcessRedisClient>> {
    KV_REGISTRY.lock().unwrap().get(handle).cloned()
}

/// JSON arg `"null"`/empty -> None.
fn opt_str(s: &str) -> Option<&str> {
    if s.is_empty() || s == "null" {
        None
    } else {
        Some(s)
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    opt_str(s).and_then(|j| serde_json::from_str(j).ok())
}

// --- RedisValue <-> JSON (manual; RedisValue has no serde derives) ---

fn redis_value_to_json(v: &RedisValue) -> Value {
    match v {
        RedisValue::String(s) => Value::String(s.clone()),
        RedisValue::Bytes(b) => Value::String(String::from_utf8_lossy(b).into_owned()),
        RedisValue::Int(i) | RedisValue::Long(i) => serde_json::Number::from(*i).into(),
        RedisValue::Bool(b) => Value::Bool(*b),
        RedisValue::Null => Value::Null,
        RedisValue::List(items) => Value::Array(items.iter().map(redis_value_to_json).collect()),
        RedisValue::Map(map) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in map {
                obj.insert(k.clone(), redis_value_to_json(val));
            }
            Value::Object(obj)
        }
    }
}

fn json_to_redis_value(v: &Value) -> RedisValue {
    match v {
        Value::Null => RedisValue::Null,
        Value::Bool(b) => RedisValue::Bool(*b),
        Value::Number(n) => n
            .as_i64()
            .map(RedisValue::Long)
            .unwrap_or_else(|| RedisValue::String(n.to_string())),
        Value::String(s) => RedisValue::String(s.clone()),
        Value::Array(arr) => RedisValue::List(arr.iter().map(json_to_redis_value).collect()),
        Value::Object(obj) => {
            let mut map = std::collections::BTreeMap::new();
            for (k, val) in obj {
                map.insert(k.clone(), json_to_redis_value(val));
            }
            RedisValue::Map(map)
        }
    }
}

// ---------------------------------------------------------------------------
// Native methods
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn redis_native_create(mut env: JNIEnv, _class: JClass) -> jstring {
    let client = InProcessRedisClient::new();
    let handle = format!("kv_{}", HANDLE_COUNTER.fetch_add(1, Ordering::SeqCst));
    KV_REGISTRY
        .lock()
        .unwrap()
        .insert(handle.clone(), Arc::new(client));
    new_jstring(&mut env, &handle)
}

#[no_mangle]
pub extern "system" fn redis_native_dispose(mut env: JNIEnv, _class: JClass, handle: JString) {
    let h = extract_jstring(&mut env, handle);
    let _ = KV_REGISTRY.lock().unwrap().remove(&h);
}

#[no_mangle]
pub extern "system" fn redis_native_set(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    key: JString,
    value_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let key = extract_jstring(&mut env, key);
    let value_json = extract_jstring(&mut env, value_json);
    let value = match serde_json::from_str::<Value>(&value_json) {
        Ok(v) => json_to_redis_value(&v),
        Err(_) => RedisValue::String(value_json),
    };
    if let Some(store) = lookup(&h) {
        if let Err(e) = store.set(&key, &value) {
            log::warn!("redis_native_set: {}", e);
        }
    }
}

#[no_mangle]
pub extern "system" fn redis_native_get(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    key: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let key = extract_jstring(&mut env, key);
    let json = match lookup(&h) {
        Some(store) => match store.get(&key) {
            Ok(v) => {
                serde_json::to_string(&redis_value_to_json(&v)).unwrap_or_else(|_| "null".into())
            }
            Err(e) => {
                log::warn!("redis_native_get: {}", e);
                "null".into()
            }
        },
        None => "null".into(),
    };
    new_jstring(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn redis_native_exists(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    key: JString,
) -> jboolean {
    let h = extract_jstring(&mut env, handle);
    let key = extract_jstring(&mut env, key);
    match lookup(&h) {
        Some(store) => store.is_exists(&key).unwrap_or(false) as jboolean,
        None => 0,
    }
}

#[no_mangle]
pub extern "system" fn redis_native_delete(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    key: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let key = extract_jstring(&mut env, key);
    if let Some(store) = lookup(&h) {
        if let Err(e) = store.delete(&key) {
            log::warn!("redis_native_delete: {}", e);
        }
    }
}

#[no_mangle]
pub extern "system" fn redis_native_exclusive_set(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    key: JString,
    value_json: JString,
    expiry_json: JString,
) -> jboolean {
    let h = extract_jstring(&mut env, handle);
    let key = extract_jstring(&mut env, key);
    let value_json = extract_jstring(&mut env, value_json);
    let value = match serde_json::from_str::<Value>(&value_json) {
        Ok(v) => json_to_redis_value(&v),
        Err(_) => RedisValue::String(value_json),
    };
    let expiry: Option<u64> = parse_json(&extract_jstring(&mut env, expiry_json));
    match lookup(&h) {
        Some(store) => store.exclusive_set(&key, &value, expiry).unwrap_or(false) as jboolean,
        None => 0,
    }
}

#[no_mangle]
pub extern "system" fn redis_native_get_by_prefix(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    prefix: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let prefix = extract_jstring(&mut env, prefix);
    let json = match lookup(&h) {
        Some(store) => match store.get_by_prefix(&prefix) {
            Ok(map) => {
                let mut obj = serde_json::Map::new();
                for (k, v) in map {
                    obj.insert(k, redis_value_to_json(&v));
                }
                serde_json::to_string(&Value::Object(obj)).unwrap_or_else(|_| "{}".into())
            }
            Err(e) => {
                log::warn!("redis_native_get_by_prefix: {}", e);
                "{}".into()
            }
        },
        None => "{}".into(),
    };
    new_jstring(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn redis_native_delete_by_prefix(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    prefix: JString,
    batch_size_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let prefix = extract_jstring(&mut env, prefix);
    let batch_size: Option<u32> = parse_json(&extract_jstring(&mut env, batch_size_json));
    if let Some(store) = lookup(&h) {
        if let Err(e) = store.delete_by_prefix(&prefix, batch_size) {
            log::warn!("redis_native_delete_by_prefix: {}", e);
        }
    }
}

#[no_mangle]
pub extern "system" fn redis_native_mget(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    keys_json: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let keys_json = extract_jstring(&mut env, keys_json);
    let keys: Vec<String> = parse_json(&keys_json).unwrap_or_default();
    let json = match lookup(&h) {
        Some(store) => {
            let key_refs: Vec<&str> = keys.iter().map(|s| s.as_str()).collect();
            match store.mget(&key_refs) {
                Ok(vals) => {
                    let arr: Vec<Value> = vals.iter().map(redis_value_to_json).collect();
                    serde_json::to_string(&arr).unwrap_or_else(|_| "[]".into())
                }
                Err(e) => {
                    log::warn!("redis_native_mget: {}", e);
                    "[]".into()
                }
            }
        }
        None => "[]".into(),
    };
    new_jstring(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn redis_native_batch_delete(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    keys_json: JString,
    batch_size_json: JString,
) -> jint {
    let h = extract_jstring(&mut env, handle);
    let keys_json = extract_jstring(&mut env, keys_json);
    let batch_size: Option<u32> = parse_json(&extract_jstring(&mut env, batch_size_json));
    let keys: Vec<String> = parse_json(&keys_json).unwrap_or_default();
    match lookup(&h) {
        Some(store) => {
            let key_refs: Vec<&str> = keys.iter().map(|s| s.as_str()).collect();
            store.batch_delete(&key_refs, batch_size).unwrap_or(0)
        }
        None => 0,
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register JniRedisStore native methods - called from JNI_OnLoad.
pub fn register_redis_store_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: redis_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDispose"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: redis_native_dispose as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSet"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: redis_native_set as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGet"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: redis_native_get as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeExists"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: redis_native_exists as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDelete"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: redis_native_delete as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeExclusiveSet"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
            ),
            fn_ptr: redis_native_exclusive_set as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetByPrefix"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: redis_native_get_by_prefix as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDeleteByPrefix"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: redis_native_delete_by_prefix as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeMget"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: redis_native_mget as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeBatchDelete"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
            ),
            fn_ptr: redis_native_batch_delete as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniRedisStore native methods: {}", e));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_value_json_roundtrip_string() {
        let v = RedisValue::String("hello".into());
        let json = redis_value_to_json(&v);
        let back = json_to_redis_value(&json);
        assert_eq!(v, back);
    }

    #[test]
    fn redis_value_json_roundtrip_long() {
        let v = RedisValue::Long(42);
        let json = redis_value_to_json(&v);
        let back = json_to_redis_value(&json);
        assert_eq!(v, back);
    }

    #[test]
    fn redis_value_json_null() {
        assert_eq!(json_to_redis_value(&Value::Null), RedisValue::Null);
        assert_eq!(redis_value_to_json(&RedisValue::Null), Value::Null);
    }
}
