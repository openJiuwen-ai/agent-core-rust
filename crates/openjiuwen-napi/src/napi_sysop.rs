//! SysOperation NAPI surface (M4): local fs/code/shell execution.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_sysop.rs`, translated from JNI to
//! NAPI. ArkTS calls `SysOperation.create(cardJson)` → `handle` (i64), then
//! each fs/code/shell method takes the handle + arguments and returns a JSON
//! string shaped like the Java `BaseResult` (`{"code":0,"message":"ok","data":{...}}`).
//! ArkTS harness tools parse `code`/`message`/`data` — this JSON shape is the
//! contract.
//!
//! All runtime methods are async; we drive them on `crate::TOKIO_RUNTIME` and
//! block the calling thread on the result (ArkTS callers are synchronous).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::common::exception::StatusCode;
use openjiuwen_core::sys_operation::{OperationMode, SysOperationCard, SysOperationRuntime};

// ============================================================
// Registry (host-testable — no NAPI FFI)
// ============================================================

lazy_static::lazy_static! {
    static ref SYSOP_REGISTRY: Arc<Mutex<HashMap<u64, Arc<SysOperationRuntime>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

fn next_handle() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
}

/// Register a runtime and return its i64 handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn sysop_store(runtime: SysOperationRuntime) -> u64 {
    let h = next_handle();
    SYSOP_REGISTRY.lock().unwrap().insert(h, Arc::new(runtime));
    h
}

/// Look up a runtime by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn sysop_get(h: u64) -> Option<Arc<SysOperationRuntime>> {
    SYSOP_REGISTRY.lock().unwrap().get(&h).cloned()
}

/// Remove a runtime by handle. Returns true if an entry existed. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn sysop_remove(h: u64) -> bool {
    SYSOP_REGISTRY.lock().unwrap().remove(&h).is_some()
}

/// Clear every SysOperationRuntime from the registry (env-teardown cleanup
/// hook, 7.4). Drops the stored `Arc<SysOperationRuntime>` values. Returns the
/// count cleared. Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_sysop_registry() -> usize {
    let mut registry = SYSOP_REGISTRY.lock().unwrap();
    let n = registry.len();
    registry.clear();
    n
}

/// Build the JSON result envelope. `data` is the serialized outcome struct.
/// (Host-testable — the contract ArkTS parses.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn ok_json(data: &serde_json::Value) -> String {
    serde_json::json!({
        "code": 0,
        "message": "ok",
        "data": data,
    })
    .to_string()
}

/// Build the error JSON envelope (uses the SysOperation error status code).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn err_json(message: &str) -> String {
    serde_json::json!({
        "code": StatusCode::SysOperationError.code(),
        "message": message,
        "data": serde_json::Value::Null,
    })
    .to_string()
}

/// Parse a `SysOperationCard` from a card JSON string. Lenient — bad JSON →
/// defaults. Mirrors jni `sysop_native_create` (`jni_sysop.rs:124-149`).
/// (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_sysop_card(card_str: &str) -> SysOperationCard {
    let card_value: serde_json::Value = serde_json::from_str(card_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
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
    SysOperationCard { id, mode, work_config }
}

// ============================================================
// Host tests — pure logic (JSON envelope + card parsing)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_json_has_code_zero_and_data() {
        let json = ok_json(&serde_json::json!({"path": "/tmp/a.txt"}));
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["code"], 0);
        assert_eq!(v["message"], "ok");
        assert_eq!(v["data"]["path"], "/tmp/a.txt");
    }

    #[test]
    fn err_json_uses_sysop_error_code() {
        let json = err_json("boom");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["code"], StatusCode::SysOperationError.code());
        assert_eq!(v["message"], "boom");
        assert_eq!(v["message"], "boom");
        assert!(v["data"].is_null());
    }

    #[test]
    fn parse_sysop_card_local_default() {
        let card = parse_sysop_card(r#"{"id":"sys1","mode":"sandbox","work_config":{"gid":"g1"}}"#);
        assert_eq!(card.id, "sys1");
        assert!(matches!(card.mode, OperationMode::Sandbox));
        assert_eq!(card.work_config["gid"], "g1");
    }

    #[test]
    fn parse_sysop_card_defaults_to_local_on_unknown_mode() {
        let card = parse_sysop_card(r#"{"id":"sys2","mode":"weird"}"#);
        assert!(matches!(card.mode, OperationMode::Local));
        assert_eq!(card.id, "sys2");
    }

    #[test]
    fn parse_sysop_card_bad_json_uses_defaults() {
        let card = parse_sysop_card("not json");
        assert_eq!(card.id, "");
        assert!(matches!(card.mode, OperationMode::Local));
    }

    #[test]
    fn sysop_registry_roundtrip() {
        let card = SysOperationCard {
            id: "t".to_string(),
            mode: OperationMode::Local,
            work_config: serde_json::Value::Object(serde_json::Map::new()),
        };
        let h = sysop_store(SysOperationRuntime::new(card));
        assert!(sysop_get(h).is_some());
        assert!(sysop_remove(h));
        assert!(sysop_get(h).is_none());
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_sysop_surface {
#![allow(dead_code)]

use super::*;
use crate::{
    napi_create_int64, napi_get_cb_info, napi_get_value_bool, napi_get_value_int32,
    napi_get_value_int64, napi_callback_info, napi_env, napi_value, napi_status,
};
use crate::napi_helpers::{extract_string, new_string};
use crate::TOKIO_RUNTIME;

/// Read up to `N` positional args from cb_info (same helper as react_agent).
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    let st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok {
        return 0;
    }
    argc
}

/// Read an i64 arg (best-effort: default 0 on parse failure).
unsafe fn get_i64(env: napi_env, v: napi_value) -> i64 {
    let mut out: i64 = 0;
    if napi_get_value_int64(env, v, &mut out) != napi_status::ok {
        return 0;
    }
    out
}

/// `SysOperation.create(cardJson) -> handle(i64)`.
pub unsafe extern "C" fn sysop_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        // Return handle 0 on missing arg (caller treats 0 as failure).
        let mut out: napi_value = std::ptr::null_mut();
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let card_str = extract_string(env, argv[0]);
    let card = parse_sysop_card(&card_str);
    let runtime = SysOperationRuntime::new(card);
    let handle = sysop_store(runtime) as i64;
    let mut out: napi_value = std::ptr::null_mut();
    let _ = napi_create_int64(env, handle, &mut out);
    out
}

/// `SysOperation.destroy(handle) -> void`.
pub unsafe extern "C" fn sysop_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let h = get_i64(env, argv[0]);
        sysop_remove(h as u64);
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// `SysOperation.readFile(handle, path, encoding) -> JSON`.
pub unsafe extern "C" fn sysop_read_file_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &err_json("readFile requires (handle, path)"));
    }
    let h = get_i64(env, argv[0]);
    let path = extract_string(env, argv[1]);
    let encoding = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let Some(runtime) = sysop_get(h as u64) else {
        return new_string(env, &err_json("sysop handle not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { runtime.read_file(&path, &encoding).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_string(env, &ok_json(&data))
        }
        Err(e) => new_string(env, &err_json(e.message())),
    }
}

/// `SysOperation.writeFile(handle, path, content) -> JSON`.
pub unsafe extern "C" fn sysop_write_file_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return new_string(env, &err_json("writeFile requires (handle, path, content)"));
    }
    let h = get_i64(env, argv[0]);
    let path = extract_string(env, argv[1]);
    let content = extract_string(env, argv[2]);
    let Some(runtime) = sysop_get(h as u64) else {
        return new_string(env, &err_json("sysop handle not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { runtime.write_file(&path, content).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_string(env, &ok_json(&data))
        }
        Err(e) => new_string(env, &err_json(e.message())),
    }
}

/// `SysOperation.listFiles(handle, path, recursive?, maxDepth?) -> JSON`.
pub unsafe extern "C" fn sysop_list_files_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &err_json("listFiles requires (handle, path)"));
    }
    let h = get_i64(env, argv[0]);
    let path = extract_string(env, argv[1]);
    let recursive = if argc >= 3 {
        let mut b: bool = false;
        if napi_get_value_bool(env, argv[2], &mut b) == napi_status::ok { b } else { false }
    } else {
        false
    };
    let max_depth = if argc >= 4 {
        let mut d: i32 = 1;
        if napi_get_value_int32(env, argv[3], &mut d) == napi_status::ok && d > 0 {
            d as usize
        } else {
            1
        }
    } else {
        1
    };
    let Some(runtime) = sysop_get(h as u64) else {
        return new_string(env, &err_json("sysop handle not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { runtime.list_files(&path, recursive, max_depth).await });
    match result {
        Ok(entries) => {
            let data = serde_json::to_value(&entries).unwrap_or(serde_json::Value::Array(vec![]));
            new_string(env, &ok_json(&data))
        }
        Err(e) => new_string(env, &err_json(e.message())),
    }
}

/// `SysOperation.searchFiles(handle, path, pattern) -> JSON`.
pub unsafe extern "C" fn sysop_search_files_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return new_string(env, &err_json("searchFiles requires (handle, path, pattern)"));
    }
    let h = get_i64(env, argv[0]);
    let path = extract_string(env, argv[1]);
    let pattern = extract_string(env, argv[2]);
    let Some(runtime) = sysop_get(h as u64) else {
        return new_string(env, &err_json("sysop handle not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { runtime.search_files(&path, &pattern).await });
    match result {
        Ok(entries) => {
            let data = serde_json::to_value(&entries).unwrap_or(serde_json::Value::Array(vec![]));
            new_string(env, &ok_json(&data))
        }
        Err(e) => new_string(env, &err_json(e.message())),
    }
}

/// `SysOperation.executeCode(handle, code, language, timeout?) -> JSON`.
pub unsafe extern "C" fn sysop_execute_code_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return new_string(env, &err_json("executeCode requires (handle, code, language)"));
    }
    let h = get_i64(env, argv[0]);
    let code = extract_string(env, argv[1]);
    let language = extract_string(env, argv[2]);
    let timeout = if argc >= 4 {
        let mut t: i32 = 300;
        if napi_get_value_int32(env, argv[3], &mut t) == napi_status::ok && t > 0 {
            t as u64
        } else {
            300
        }
    } else {
        300
    };
    let Some(runtime) = sysop_get(h as u64) else {
        return new_string(env, &err_json("sysop handle not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { runtime.execute_code(&code, &language, timeout).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_string(env, &ok_json(&data))
        }
        Err(e) => new_string(env, &err_json(e.message())),
    }
}

/// `SysOperation.executeCmd(handle, command, cwd?, timeout?) -> JSON`.
pub unsafe extern "C" fn sysop_execute_cmd_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &err_json("executeCmd requires (handle, command)"));
    }
    let h = get_i64(env, argv[0]);
    let command = extract_string(env, argv[1]);
    let cwd_str = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let cwd = if cwd_str.is_empty() { None } else { Some(cwd_str.as_str()) };
    let timeout = if argc >= 4 {
        let mut t: i32 = 300;
        if napi_get_value_int32(env, argv[3], &mut t) == napi_status::ok && t > 0 {
            t as u64
        } else {
            300
        }
    } else {
        300
    };
    let Some(runtime) = sysop_get(h as u64) else {
        return new_string(env, &err_json("sysop handle not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { runtime.execute_cmd(&command, cwd, timeout).await });
    match result {
        Ok(outcome) => {
            let data = serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null);
            new_string(env, &ok_json(&data))
        }
        Err(e) => new_string(env, &err_json(e.message())),
    }
}
} // end mod napi_sysop_surface (ohos-gated)

/// Build the sysop property descriptors so `module_init` can register them.
/// Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn sysop_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        // B01: `sys*` → `sysOperation*` (spec §3: `sys` 是模块名 `sys_operation`
        // 的截断，§2-2 禁简写).
        method!("sysOperationCreate", napi_sysop_surface::sysop_create_cb),
        method!("sysOperationDestroy", napi_sysop_surface::sysop_destroy_cb),
        method!("sysOperationReadFile", napi_sysop_surface::sysop_read_file_cb),
        method!("sysOperationWriteFile", napi_sysop_surface::sysop_write_file_cb),
        method!("sysOperationListFiles", napi_sysop_surface::sysop_list_files_cb),
        method!("sysOperationSearchFiles", napi_sysop_surface::sysop_search_files_cb),
        method!("sysOperationExecuteCode", napi_sysop_surface::sysop_execute_code_cb),
        method!("sysOperationExecuteCmd", napi_sysop_surface::sysop_execute_cmd_cb),
    ]
}
