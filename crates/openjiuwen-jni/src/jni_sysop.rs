//! JNI bridge for SysOperationRuntime — local fs/code/shell execution.
//!
//! Java `com.openjiuwen.core.sysop.SysOperation` holds a `long` handle returned
//! by `nativeSysOperationCreate`; each fs/code/shell method calls back here
//! with the handle + arguments, and receives a JSON string shaped like
//! agent-core-java's `BaseResult` (`{"code":0,"message":"...","data":{...}}`).
//! The Java harness tools (`CodeTool`/`ReadFileTool`/`SkillTool`) read
//! `code`/`message`/`data` reflectively, so this JSON shape is the contract.
//!
//! All runtime methods are async; we drive them on the crate TOKIO_RUNTIME
//! and block the JVM thread on the result (Java callers are synchronous).

use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::{jlong, jstring};
use jni::JNIEnv;

use openjiuwen_core::common::exception::StatusCode;
use openjiuwen_core::sys_operation::card::{OperationMode, SysOperationCard};
use openjiuwen_core::sys_operation::runtime::SysOperationRuntime;

use crate::helpers::{extract_jstring, new_jstring};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniSysOperation";

lazy_static::lazy_static! {
    static ref SYSOP_REGISTRY: Arc<Mutex<std::collections::HashMap<u64, Arc<SysOperationRuntime>>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));
}

fn next_handle() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
}

fn store(runtime: SysOperationRuntime) -> u64 {
    let h = next_handle();
    SYSOP_REGISTRY.lock().unwrap().insert(h, Arc::new(runtime));
    h
}

fn get(h: jlong) -> Option<Arc<SysOperationRuntime>> {
    SYSOP_REGISTRY.lock().unwrap().get(&(h as u64)).cloned()
}

fn remove(h: jlong) -> bool {
    SYSOP_REGISTRY.lock().unwrap().remove(&(h as u64)).is_some()
}

/// Build the JSON result envelope. `data` is the serialized outcome struct.
fn ok_json(data: &serde_json::Value) -> String {
    serde_json::json!({
        "code": 0,
        "message": "ok",
        "data": data,
    })
    .to_string()
}

fn err_json(message: &str) -> String {
    serde_json::json!({
        "code": StatusCode::SysOperationError.code(),
        "message": message,
        "data": serde_json::Value::Null,
    })
    .to_string()
}

pub fn register_sysop_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)J"),
            fn_ptr: sysop_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: sysop_native_destroy as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeReadFile"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: sysop_native_read_file as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeWriteFile"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: sysop_native_write_file as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListFiles"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;ZI)Ljava/lang/String;"),
            fn_ptr: sysop_native_list_files as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSearchFiles"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: sysop_native_search_files as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeExecuteCode"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;I)Ljava/lang/String;",
            ),
            fn_ptr: sysop_native_execute_code as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeExecuteCmd"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;I)Ljava/lang/String;",
            ),
            fn_ptr: sysop_native_execute_cmd as *mut std::ffi::c_void,
        },
    ];
    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!("Failed to register JniSysOperation native methods: {}", e)
        });
}

#[no_mangle]
pub extern "system" fn sysop_native_create(
    mut env: JNIEnv,
    _class: JClass,
    card_json: JString,
) -> jlong {
    let card_str = extract_jstring(&mut env, card_json);
    let card_value: serde_json::Value = match serde_json::from_str(&card_str) {
        Ok(v) => v,
        Err(_) => serde_json::json!({}),
    };
    // Build a SysOperationCard from JSON. The Java side sends the full card
    // (id/mode/work_config). We parse defensively.
    let id = card_value
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mode = card_value
        .get("mode")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| "local".to_string());
    let mode = if mode == "sandbox" {
        OperationMode::Sandbox
    } else {
        OperationMode::Local
    };
    let work_config = card_value
        .get("work_config")
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let card = SysOperationCard {
        id,
        mode,
        work_config,
    };
    let runtime = SysOperationRuntime::new(card);
    store(runtime) as jlong
}

#[no_mangle]
pub extern "system" fn sysop_native_destroy(_env: JNIEnv, _class: JClass, handle: jlong) {
    let _ = remove(handle);
}

#[no_mangle]
pub extern "system" fn sysop_native_read_file(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    path: JString,
    encoding: JString,
) -> jstring {
    let path = extract_jstring(&mut env, path);
    let encoding = extract_jstring(&mut env, encoding);
    let runtime = match get(handle) {
        Some(r) => r,
        None => return new_jstring(&mut env, &err_json("sysop handle not found")),
    };
    let result = crate::TOKIO_RUNTIME.block_on(async { runtime.read_file(&path, &encoding).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_jstring(&mut env, &ok_json(&data))
        }
        Err(e) => new_jstring(&mut env, &err_json(e.message())),
    }
}

#[no_mangle]
pub extern "system" fn sysop_native_write_file(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    path: JString,
    content: JString,
) -> jstring {
    let path = extract_jstring(&mut env, path);
    let content = extract_jstring(&mut env, content);
    let runtime = match get(handle) {
        Some(r) => r,
        None => return new_jstring(&mut env, &err_json("sysop handle not found")),
    };
    let result = crate::TOKIO_RUNTIME.block_on(async { runtime.write_file(&path, content).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_jstring(&mut env, &ok_json(&data))
        }
        Err(e) => new_jstring(&mut env, &err_json(e.message())),
    }
}

#[no_mangle]
pub extern "system" fn sysop_native_list_files(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    path: JString,
    recursive: jni::sys::jboolean,
    max_depth: jni::sys::jint,
) -> jstring {
    let path = extract_jstring(&mut env, path);
    let recursive = recursive != 0;
    let max_depth = if max_depth <= 0 {
        1
    } else {
        max_depth as usize
    };
    let runtime = match get(handle) {
        Some(r) => r,
        None => return new_jstring(&mut env, &err_json("sysop handle not found")),
    };
    let result = crate::TOKIO_RUNTIME
        .block_on(async { runtime.list_files(&path, recursive, max_depth).await });
    match result {
        Ok(entries) => {
            let data = serde_json::to_value(&entries).unwrap_or(serde_json::Value::Array(vec![]));
            new_jstring(&mut env, &ok_json(&data))
        }
        Err(e) => new_jstring(&mut env, &err_json(e.message())),
    }
}

#[no_mangle]
pub extern "system" fn sysop_native_search_files(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    path: JString,
    pattern: JString,
) -> jstring {
    let path = extract_jstring(&mut env, path);
    let pattern = extract_jstring(&mut env, pattern);
    let runtime = match get(handle) {
        Some(r) => r,
        None => return new_jstring(&mut env, &err_json("sysop handle not found")),
    };
    let result =
        crate::TOKIO_RUNTIME.block_on(async { runtime.search_files(&path, &pattern).await });
    match result {
        Ok(entries) => {
            let data = serde_json::to_value(&entries).unwrap_or(serde_json::Value::Array(vec![]));
            new_jstring(&mut env, &ok_json(&data))
        }
        Err(e) => new_jstring(&mut env, &err_json(e.message())),
    }
}

#[no_mangle]
pub extern "system" fn sysop_native_execute_code(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    code: JString,
    language: JString,
    timeout: jni::sys::jint,
) -> jstring {
    let code = extract_jstring(&mut env, code);
    let language = extract_jstring(&mut env, language);
    let timeout = if timeout <= 0 { 300 } else { timeout as u64 };
    let runtime = match get(handle) {
        Some(r) => r,
        None => return new_jstring(&mut env, &err_json("sysop handle not found")),
    };
    let result = crate::TOKIO_RUNTIME
        .block_on(async { runtime.execute_code(&code, &language, timeout).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_jstring(&mut env, &ok_json(&data))
        }
        Err(e) => new_jstring(&mut env, &err_json(e.message())),
    }
}

#[no_mangle]
pub extern "system" fn sysop_native_execute_cmd(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    command: JString,
    cwd: JString,
    timeout: jni::sys::jint,
) -> jstring {
    let command = extract_jstring(&mut env, command);
    let cwd_str = extract_jstring(&mut env, cwd);
    let cwd = if cwd_str.is_empty() {
        None
    } else {
        Some(cwd_str.as_str())
    };
    let timeout = if timeout <= 0 { 300 } else { timeout as u64 };
    let runtime = match get(handle) {
        Some(r) => r,
        None => return new_jstring(&mut env, &err_json("sysop handle not found")),
    };
    let result =
        crate::TOKIO_RUNTIME.block_on(async { runtime.execute_cmd(&command, cwd, timeout).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_jstring(&mut env, &ok_json(&data))
        }
        Err(e) => new_jstring(&mut env, &err_json(e.message())),
    }
}
