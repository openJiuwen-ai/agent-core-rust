//! JNI bridge for the Rust MCP client.
//!
//! Java `JniMcpClient` (implements `com.openjiuwen.core.foundation.tool.mcp.McpClient`)
//! holds a `long handle` into `MCP_REGISTRY`; each method calls the matching
//! native here, which `block_on`s the async Rust method on `TOKIO_RUNTIME`.
//!
//! `nativeCreate` dispatches to [`openjiuwen_core::foundation::tool::mcp::build_client`],
//! which picks `StdioMcpClient` or `StreamableHttpMcpClient` by
//! `client_type`. The registry holds `Arc<dyn McpClient>` so both transports
//! share one handle table.
//!
//! JSON is the boundary format: config in (mcpCreate), tool-list JSON out
//! (mcpListTools), call result JSON out (mcpCallTool). This mirrors the
//! jni_sysop pattern.

use std::collections::HashMap;
use std::sync::Arc;

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use lazy_static::lazy_static;
use tokio::sync::Mutex;

use openjiuwen_core::foundation::tool::mcp::task::mcp_task_client::McpTaskClient;
use openjiuwen_core::foundation::tool::mcp::task::McpTaskClientCapabilities;
use openjiuwen_core::foundation::tool::mcp::{McpClient, McpServerConfig, McpToolCard, NO_TIMEOUT};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniMcpClient";

lazy_static! {
    static ref MCP_REGISTRY: Arc<Mutex<HashMap<u64, Arc<dyn McpClient>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    static ref NEXT_ID: Arc<std::sync::atomic::AtomicU64> =
        Arc::new(std::sync::atomic::AtomicU64::new(1));
}

/// Insert a client, return its handle.
async fn register(client: Arc<dyn McpClient>) -> u64 {
    let h = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    MCP_REGISTRY.lock().await.insert(h, client);
    h
}

/// Fetch a client Arc by handle.
async fn get(h: jlong) -> Option<Arc<dyn McpClient>> {
    MCP_REGISTRY.lock().await.get(&(h as u64)).cloned()
}

/// Remove a client by handle (returns true if it existed).
async fn remove(h: jlong) -> bool {
    MCP_REGISTRY.lock().await.remove(&(h as u64)).is_some()
}

type jlong = jni::sys::jlong;

/// JniMcpClient.nativeCreate(configJson) -> long handle
/// Creates a client via `build_client` (does NOT connect yet). Config JSON
/// shape matches Java McpServerConfig (server_id/server_name/server_path/
/// client_type/params). `client_type` "stdio" → StdioMcpClient,
/// "streamable_http" → StreamableHttpMcpClient (reads params.url).
#[no_mangle]
pub extern "system" fn nativeCreate(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jlong {
    let cfg_str: String = match env.get_string(&config_json) {
        Ok(s) => s.into(),
        Err(e) => {
            log::error!("JniMcpClient.nativeCreate: get_string failed: {}", e);
            return 0;
        }
    };
    let config: McpServerConfig = match serde_json::from_str(&cfg_str) {
        Ok(c) => c,
        Err(e) => {
            log::error!("JniMcpClient.nativeCreate: parse config failed: {}", e);
            return 0;
        }
    };
    let client = openjiuwen_core::foundation::tool::mcp::build_client(config);
    crate::TOKIO_RUNTIME.block_on(async { register(client).await }) as jlong
}

/// JniMcpClient.nativeConnect(handle, retryTimes, timeout) -> boolean
#[no_mangle]
pub extern "system" fn nativeConnect(
    mut _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    retry_times: jint,
    timeout: jfloat,
) -> jboolean {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return JNI_FALSE,
    };
    let result = crate::TOKIO_RUNTIME
        .block_on(async { client.connect(retry_times as u32, timeout as f32).await });
    match result {
        Ok(b) => {
            if b {
                JNI_TRUE
            } else {
                JNI_FALSE
            }
        }
        Err(e) => {
            log::warn!("JniMcpClient.nativeConnect: {}", e.message());
            JNI_FALSE
        }
    }
}

/// JniMcpClient.nativeDisconnect(handle, timeout) -> boolean
#[no_mangle]
pub extern "system" fn nativeDisconnect(
    mut _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    timeout: jfloat,
) -> jboolean {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return JNI_TRUE,
    };
    let result = crate::TOKIO_RUNTIME.block_on(async { client.disconnect(timeout as f32).await });
    match result {
        Ok(b) => {
            if b {
                JNI_TRUE
            } else {
                JNI_FALSE
            }
        }
        Err(_) => JNI_FALSE,
    }
}

/// JniMcpClient.nativeListTools(handle, timeout) -> String (JSON array of McpToolCard)
/// Returns a JSON array: [{"name","server_name","description","input_params"}, ...]
#[no_mangle]
pub extern "system" fn nativeListTools(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    timeout: jfloat,
) -> jstring {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let tools: Vec<McpToolCard> =
        match crate::TOKIO_RUNTIME.block_on(async { client.list_tools(timeout as f32).await }) {
            Ok(t) => t,
            Err(e) => {
                return jni_error_string(&mut env, &format!("listTools failed: {}", e.message()));
            }
        };
    let json = serde_json::to_string(&tools).unwrap_or_else(|e| format!("[]"));
    log::debug!("JniMcpClient.nativeListTools: {} tools", tools.len());
    match env.new_string(&json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniMcpClient.nativeCallTool(handle, toolName, argsJson, timeout) -> String (JSON result)
/// argsJson is a JSON object of named params; result JSON is the compact content
/// (text string or placeholder).
#[no_mangle]
pub extern "system" fn nativeCallTool(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    tool_name: JString,
    args_json: JString,
    timeout: jfloat,
) -> jstring {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let name: String = match env.get_string(&tool_name) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "toolName get_string failed"),
    };
    let args_str: String = match env.get_string(&args_json) {
        Ok(s) => s.into(),
        Err(_) => "".to_string(),
    };
    let args: serde_json::Value = if args_str.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&args_str).unwrap_or(serde_json::Value::Null)
    };
    let result = crate::TOKIO_RUNTIME
        .block_on(async { client.call_tool(&name, &args, timeout as f32).await });
    match result {
        Ok(r) => {
            let json = serde_json::to_string(&r).unwrap_or_else(|_| "\"\"".to_string());
            match env.new_string(&json) {
                Ok(s) => s.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
        Err(e) => jni_error_string(
            &mut env,
            &format!("callTool '{}' failed: {}", name, e.message()),
        ),
    }
}

/// JniMcpClient.nativeDestroy(handle) -> void
#[no_mangle]
pub extern "system" fn nativeDestroy(mut _env: JNIEnv, _class: JClass, handle: jlong) {
    // Drop the client — StdioMcpClient's Drop disconnects (kills child).
    let _ = crate::TOKIO_RUNTIME.block_on(async { remove(handle).await });
}

/// JniMcpClient.nativeSendCustomRequest(handle, method, paramsJson, timeout) -> String
/// Sends an arbitrary MCP JSON-RPC request (e.g. `tasks/get`, `tasks/update`,
/// `tasks/result`, or a task-augmented `tools/call` carrying `_meta`/`task`)
/// and returns the raw response JSON. Core does NOT interpret task semantics
/// — the host (extension adapter) builds `params` per the MCP spec and parses
/// the returned JSON itself.
#[no_mangle]
pub extern "system" fn nativeSendCustomRequest(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    method: JString,
    params_json: JString,
    timeout: jfloat,
) -> jstring {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let method_s: String = match env.get_string(&method) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "method get_string failed"),
    };
    let params_str: String = match env.get_string(&params_json) {
        Ok(s) => s.into(),
        Err(_) => "".to_string(),
    };
    let params: serde_json::Value = if params_str.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&params_str).unwrap_or(serde_json::Value::Null)
    };
    let result = crate::TOKIO_RUNTIME.block_on(async {
        client
            .send_custom_request(&method_s, &params, timeout as f32)
            .await
    });
    match result {
        Ok(v) => {
            let json = serde_json::to_string(&v).unwrap_or_else(|_| "null".to_string());
            match env.new_string(&json) {
                Ok(s) => s.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
        Err(e) => jni_error_string(
            &mut env,
            &format!("sendCustomRequest '{}' failed: {}", method_s, e.message()),
        ),
    }
}

/// Register JniMcpClient native methods — called from JNI_OnLoad.

// --- mcp.task native task methods (sunk to rust McpTaskClient) ---

/// JniMcpClient.nativeTaskCall(handle, toolName, argsJson, metaJson, timeout) -> JSON
/// Task-augmented tools/call via rust McpTaskClient::call_tool_with_meta.
#[no_mangle]
pub extern "system" fn nativeTaskCall(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    tool_name: JString,
    args_json: JString,
    meta_json: JString,
    timeout: jfloat,
) -> jstring {
    let client = match get_sync(handle) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let name = match extract_str(&mut env, &tool_name) {
        Some(s) => s,
        None => return jni_error_string(&mut env, "toolName get_string failed"),
    };
    let args = parse_json_or_null(&args_json, &mut env, "argsJson");
    let meta = parse_json_or_null(&meta_json, &mut env, "metaJson");
    let result = crate::TOKIO_RUNTIME.block_on(async {
        McpTaskClient::new(client)
            .call_tool_with_meta(&name, &args, if meta.is_null() { None } else { Some(&meta) }, timeout)
            .await
    });
    match result {
        Ok(v) => json_to_jstring(&mut env, &v),
        Err(e) => jni_error_string(&mut env, &format!("taskCall '{}' failed: {}", name, e.message())),
    }
}

/// JniMcpClient.nativeTaskCreate(handle, toolName, argsJson, metaJson, timeout) -> McpTaskState JSON
#[no_mangle]
pub extern "system" fn nativeTaskCreate(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    tool_name: JString,
    args_json: JString,
    meta_json: JString,
    timeout: jfloat,
) -> jstring {
    let client = match get_sync(handle) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let name = match extract_str(&mut env, &tool_name) {
        Some(s) => s,
        None => return jni_error_string(&mut env, "toolName get_string failed"),
    };
    let args = parse_json_or_null(&args_json, &mut env, "argsJson");
    let meta = parse_json_or_null(&meta_json, &mut env, "metaJson");
    let result = crate::TOKIO_RUNTIME.block_on(async {
        McpTaskClient::new(client)
            .create_task(&name, &args, if meta.is_null() { None } else { Some(&meta) }, timeout)
            .await
    });
    match result {
        Ok(state) => json_to_jstring(&mut env, &serde_json::to_value(state).unwrap_or(serde_json::Value::Null)),
        Err(e) => jni_error_string(&mut env, &format!("taskCreate '{}' failed: {}", name, e.message())),
    }
}

/// JniMcpClient.nativeTaskGet(handle, taskId) -> McpTaskState JSON
#[no_mangle]
pub extern "system" fn nativeTaskGet(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    task_id: JString,
) -> jstring {
    let client = match get_sync(handle) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let tid = match extract_str(&mut env, &task_id) {
        Some(s) => s,
        None => return jni_error_string(&mut env, "taskId get_string failed"),
    };
    let result = crate::TOKIO_RUNTIME
        .block_on(async { McpTaskClient::new(client).get_task(&tid).await });
    match result {
        Ok(state) => json_to_jstring(&mut env, &serde_json::to_value(state).unwrap_or(serde_json::Value::Null)),
        Err(e) => jni_error_string(&mut env, &format!("taskGet '{}' failed: {}", tid, e.message())),
    }
}

/// JniMcpClient.nativeTaskSubmit(handle, taskId, payloadJson) -> McpTaskState JSON
#[no_mangle]
pub extern "system" fn nativeTaskSubmit(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    task_id: JString,
    payload_json: JString,
) -> jstring {
    let client = match get_sync(handle) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let tid = match extract_str(&mut env, &task_id) {
        Some(s) => s,
        None => return jni_error_string(&mut env, "taskId get_string failed"),
    };
    let payload = parse_json_or_null(&payload_json, &mut env, "payloadJson");
    let result = crate::TOKIO_RUNTIME.block_on(async {
        McpTaskClient::new(client).submit_task_result(&tid, &payload).await
    });
    match result {
        Ok(state) => json_to_jstring(&mut env, &serde_json::to_value(state).unwrap_or(serde_json::Value::Null)),
        Err(e) => jni_error_string(&mut env, &format!("taskSubmit '{}' failed: {}", tid, e.message())),
    }
}

/// JniMcpClient.nativeTaskFetchFinal(handle, taskId) -> CallToolResult JSON
#[no_mangle]
pub extern "system" fn nativeTaskFetchFinal(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    task_id: JString,
) -> jstring {
    let client = match get_sync(handle) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "MCP client not found"),
    };
    let tid = match extract_str(&mut env, &task_id) {
        Some(s) => s,
        None => return jni_error_string(&mut env, "taskId get_string failed"),
    };
    let result = crate::TOKIO_RUNTIME
        .block_on(async { McpTaskClient::new(client).fetch_final_result(&tid).await });
    match result {
        Ok(v) => json_to_jstring(&mut env, &v),
        Err(e) => jni_error_string(&mut env, &format!("taskFetchFinal '{}' failed: {}", tid, e.message())),
    }
}

fn get_sync(handle: jlong) -> Option<Arc<dyn McpClient>> {
    crate::TOKIO_RUNTIME.block_on(async { get(handle).await })
}

fn extract_str(env: &mut JNIEnv, s: &JString) -> Option<String> {
    env.get_string(s).ok().map(|j| j.into())
}

fn parse_json_or_null(json: &JString, env: &mut JNIEnv, label: &str) -> serde_json::Value {
    match extract_str(env, json) {
        Some(s) if !s.trim().is_empty() => {
            serde_json::from_str(&s).unwrap_or_else(|_| serde_json::Value::Null)
        }
        _ => serde_json::Value::Null,
    }
}

fn json_to_jstring(env: &mut JNIEnv, v: &serde_json::Value) -> jstring {
    let json = serde_json::to_string(v).unwrap_or_else(|_| "null".to_string());
    match env.new_string(&json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

pub fn register_mcp_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)J"),
            fn_ptr: nativeCreate as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeConnect"),
            sig: jni::strings::JNIString::from("(JIF)Z"),
            fn_ptr: nativeConnect as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDisconnect"),
            sig: jni::strings::JNIString::from("(JF)Z"),
            fn_ptr: nativeDisconnect as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListTools"),
            sig: jni::strings::JNIString::from("(JF)Ljava/lang/String;"),
            fn_ptr: nativeListTools as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCallTool"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;F)Ljava/lang/String;",
            ),
            fn_ptr: nativeCallTool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSendCustomRequest"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;F)Ljava/lang/String;",
            ),
            fn_ptr: nativeSendCustomRequest as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: nativeDestroy as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTaskCall"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;F)Ljava/lang/String;",
            ),
            fn_ptr: nativeTaskCall as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTaskCreate"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;F)Ljava/lang/String;",
            ),
            fn_ptr: nativeTaskCreate as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTaskGet"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;)Ljava/lang/String;"),
            fn_ptr: nativeTaskGet as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTaskSubmit"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: nativeTaskSubmit as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTaskFetchFinal"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;)Ljava/lang/String;"),
            fn_ptr: nativeTaskFetchFinal as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniMcpClient native methods: {}", e));
}

fn jni_error_string(env: &mut JNIEnv, msg: &str) -> jstring {
    // Return the error message as a JSON string so the Java side can parse
    // it uniformly (it expects a JSON value).
    let json = serde_json::to_string(msg).unwrap_or_else(|_| "\"\"".to_string());
    match env.new_string(&json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

use jni::sys::{jboolean, jfloat, jint, JNI_FALSE, JNI_TRUE};
