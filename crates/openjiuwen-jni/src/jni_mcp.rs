//! JNI bridge for the Rust MCP client.
//!
//! Java `JniMcpClient` (implements `com.openjiuwen.core.foundation.tool.mcp.McpClient`)
//! holds a `long handle` into `MCP_REGISTRY`; each method calls the matching
//! native here, which `block_on`s the async Rust method on `TOKIO_RUNTIME`.
//!
//! `nativeCreate` dispatches to [`openjiuwen_core::foundation::tool::mcp::create_client`],
//! which picks `StdioMcpClient` or `StreamableHttpMcpClient` by
//! `client_type`. The registry holds `Arc<dyn McpClient>` so both transports
//! share one handle table.
//!
//! JSON is the boundary format: config in (mcpCreate), tool-list JSON out
//! (mcpListTools), call result JSON out (mcpCallTool). This mirrors the
//! jni_sysop pattern.

use std::collections::HashMap;
use std::sync::Arc;

use jni::objects::{JClass, JObject, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use lazy_static::lazy_static;
use tokio::sync::Mutex;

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

/// Shared handle lookup for MCP tool registration (`nativeRegisterMcpTools`).
pub(crate) async fn mcp_client_by_handle(h: jlong) -> Option<Arc<dyn McpClient>> {
    get(h).await
}

/// Remove a client by handle (returns true if it existed).
async fn remove(h: jlong) -> bool {
    MCP_REGISTRY.lock().await.remove(&(h as u64)).is_some()
}

type jlong = jni::sys::jlong;

/// JniMcpClient.nativeCreate(configJson) -> long handle
/// Creates a client via `create_client` (mirrors Java `McpClientFactory.create`;
/// does NOT connect yet). Config JSON shape matches Java McpServerConfig
/// (server_id/server_name/server_path/client_type/params). Unknown
/// `client_type` returns 0 (Java side throws).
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
    let client = match openjiuwen_core::foundation::tool::mcp::create_client(config) {
        Ok(c) => c,
        Err(e) => {
            log::error!("JniMcpClient.nativeCreate: create_client failed: {}", e.message());
            return 0;
        }
    };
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

/// Register JniMcpClient native methods — called from JNI_OnLoad.
fn mcp_native_set_request_timeout_seconds(_env: &mut JNIEnv, _obj: JObject, seconds: jlong) {
    if seconds > 0 {
        openjiuwen_core::foundation::tool::mcp::client::sdk_mcp_client::set_request_timeout_override_seconds(seconds as u64);
    }
}

/// Register native methods on `JNI_OnLoad`.
pub fn register_mcp_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetMcpRequestTimeoutSeconds"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: mcp_native_set_request_timeout_seconds as *mut std::ffi::c_void,
        },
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
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: nativeDestroy as *mut std::ffi::c_void,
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
