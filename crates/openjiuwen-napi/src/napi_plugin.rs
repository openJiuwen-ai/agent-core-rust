//! `plugin` NAPI surface (B11): the host-side dynamic-library plugin runtime.
//!
//! `plugin` is a layer-1 module (spec §1) whose whole purpose is to **load a
//! host-supplied dylib plugin and drive it**: read `plugin.json` config →
//! `dlopen` the shared library → create an instance → `init` it → call its
//! context-engine (`compact` / `assemble`) or tool-search (`tool_search`) face.
//! jni has **no** plugin natives (its `.so` is loaded by the OHOS app, not the
//! Java layer), so this whole surface is napi-originated; the boundary contract
//! is the JSON protocol (spec §4) with positional args and JSON string payloads.
//!
//! Every `PluginManager` / `LoadedPlugin` method is **synchronous** (no
//! `tokio`, no `.await`) and takes only `&str` / JSON data — so the faces are
//! plain `block_on`-free calls on the ArkTS thread (the safe-`block_on` rule is
//! moot here: there is no async and nothing calls back into the host).
//!
//! # Faces (11)
//!
//! Manager lifecycle:
//! * `pluginGetAbiVersion() -> number` — core `PLUGIN_ABI_VERSION` (3), for a
//!   host compat check before loading.
//! * `pluginCreateManager(pathsJson) -> handle(number)` — `from_config_files`
//!   over a JSON array of `plugin.json` paths; `0` on failure.
//! * `pluginLoadSlots(managerHandle, slotsJson) -> JSON` — `load_slots` over a
//!   JSON `{slot: alias}` map; returns a JSON array of `{slot, message}`
//!   failures (empty array = every slot activated).
//! * `pluginGetExternalLibrary(managerHandle, slot) -> JSON` — the loaded
//!   dylib's `{slot, alias, kind}` (`kind` = `PluginKind` code), or `{}`.
//! * `pluginDestroyManager(managerHandle) -> void`.
//!
//! Instance lifecycle + calls:
//! * `pluginCreateInstance(managerHandle, slot) -> handle(number)` —
//!   `create_plugin_instance`; `0` on failure.
//! * `pluginInitializeInstance(instanceHandle, sessionId, modelPolicyJson,
//!   userDataRoot) -> JSON` — `init_external`; `{"result_type":"ok"}` or the
//!   boundary error JSON.
//! * `pluginCompact(instanceHandle, input) -> JSON` — the context-engine
//!   `compact` result `{stable_prefix, mutable_part, stable_hash}`.
//! * `pluginAssemble(instanceHandle, input) -> JSON` — the `assemble` result,
//!   same shape.
//! * `pluginSearchTool(instanceHandle, query) -> JSON` — the tool-search result
//!   `{"result": "..."}`.
//! * `pluginDestroyInstance(instanceHandle) -> void`.
//!
//! # Deliberately **not** exposed (recorded in 规范 §11)
//!
//! * `PluginManager::register_builtin_context_engine` /
//!   `register_builtin_tool_search` — both take `Arc<dyn Builtin*>` (a Rust
//!   trait object the host cannot implement across FFI); and
//!   `create_builtin_instance` only works for a *pre-registered* builtin, so a
//!   builtin plugin is Rust-only by construction. The external (`.so`) path —
//!   the whole point of the module — is fully reachable and is what these faces
//!   drive.
//! * `PluginManager::from_installs` — subsumed by `pluginCreateManager`: the
//!   installs map is exactly what `from_config_files` parses out of a
//!   `plugin.json`, which the host writes (阶段 1 of the lifecycle doc).
//! * `LoadedPlugin::session_id()` / `LoadedPluginLibrary::version` — the host
//!   supplied the session id at `init`, and `version` has no public accessor.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

// `ModelPolicySnapshot` is used only by the ohos-gated `plugin_initialize`
// callback; the rest are used by the pure helpers below and by tests.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::plugin::{
    ContextResult, LoadedPlugin, ModelPolicySnapshot, PluginKind, PluginManager, PLUGIN_ABI_VERSION,
};

// ============================================================
// Registries + pure helpers (host-testable — no NAPI FFI)
// ============================================================

lazy_static::lazy_static! {
    /// Live `PluginManager` handles (the `number` returned by
    /// `pluginCreateManager`). A manager owns the loaded `Arc<Library>` dylibs,
    /// so it must outlive every instance created from it.
    static ref PLUGIN_MANAGER_REGISTRY: Arc<Mutex<HashMap<u64, Arc<Mutex<PluginManager>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    /// Live `LoadedPlugin` handles (`pluginCreateInstance`). Dropping an entry
    /// drops the plugin instance, which for an external plugin runs its
    /// `dispose` + `destroy` vtable and (via `Arc<Library>`) `dlclose`s.
    static ref PLUGIN_INSTANCE_REGISTRY: Arc<Mutex<HashMap<u64, Arc<Mutex<LoadedPlugin>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

static NEXT_PLUGIN_MANAGER_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static NEXT_PLUGIN_INSTANCE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Insert a manager, return its handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_manager_store(m: PluginManager) -> u64 {
    let h = NEXT_PLUGIN_MANAGER_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    PLUGIN_MANAGER_REGISTRY
        .lock()
        .unwrap()
        .insert(h, Arc::new(Mutex::new(m)));
    h
}

/// Fetch a manager by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_manager_get(h: u64) -> Option<Arc<Mutex<PluginManager>>> {
    PLUGIN_MANAGER_REGISTRY.lock().unwrap().get(&h).cloned()
}

/// Remove a manager by handle. Returns true if an entry existed.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_manager_remove(h: u64) -> bool {
    PLUGIN_MANAGER_REGISTRY.lock().unwrap().remove(&h).is_some()
}

/// Insert an instance, return its handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_instance_store(p: LoadedPlugin) -> u64 {
    let h = NEXT_PLUGIN_INSTANCE_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    PLUGIN_INSTANCE_REGISTRY
        .lock()
        .unwrap()
        .insert(h, Arc::new(Mutex::new(p)));
    h
}

/// Fetch an instance by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_instance_get(h: u64) -> Option<Arc<Mutex<LoadedPlugin>>> {
    PLUGIN_INSTANCE_REGISTRY.lock().unwrap().get(&h).cloned()
}

/// Remove an instance by handle. Returns true if an entry existed.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_instance_remove(h: u64) -> bool {
    PLUGIN_INSTANCE_REGISTRY.lock().unwrap().remove(&h).is_some()
}

/// Clear both registries (env-teardown cleanup hook, spec §8.3). Dropping a
/// manager drops its `Arc<Library>` dylibs; dropping an instance runs the
/// plugin's `dispose`/`destroy` vtable. All sync drops — no `block_on` here
/// (see `napi_cleanup`'s safety note). Returns `(managers, instances)` cleared.
/// Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_plugin_registries() -> (usize, usize) {
    let managers = {
        let mut g = PLUGIN_MANAGER_REGISTRY.lock().unwrap();
        let n = g.len();
        g.clear();
        n
    };
    let instances = {
        let mut g = PLUGIN_INSTANCE_REGISTRY.lock().unwrap();
        let n = g.len();
        g.clear();
        n
    };
    (managers, instances)
}

/// Build the boundary-error JSON string plugin callbacks emit, so the ohos
/// surface returns a uniform shape. `code` is one of `ERR_PLUGIN_HANDLE` /
/// `ERR_PLUGIN_CALL` (segment `121200`–`121299`, spec §7.3).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_err_json(msg: &str, code: i32) -> String {
    let error = serde_json::json!({
        "code": code,
        "message": msg,
        "result_type": "error",
    });
    serde_json::to_string(&error)
        .unwrap_or_else(|_| format!(r#"{{"code":{code},"message":"","result_type":"error"}}"#))
}

/// The numeric code of a [`PluginKind`] (`ContextEngine = 1`, `ToolSearch = 2`).
/// The `#[repr(u32)]` enum crosses as a plain integer (spec §4).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn plugin_kind_code(kind: PluginKind) -> i64 {
    kind as i64
}

/// The `ContextResult` → JSON shape (`stable_hash` is `null` when absent).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn context_result_json(r: &ContextResult) -> serde_json::Value {
    serde_json::json!({
        "stable_prefix": r.stable_prefix,
        "mutable_part": r.mutable_part,
        "stable_hash": r.stable_hash,
    })
}

/// The loaded-dylib introspection shape.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn external_library_json(slot: &str, alias: &str, kind: PluginKind) -> serde_json::Value {
    serde_json::json!({
        "slot": slot,
        "alias": alias,
        "kind": plugin_kind_code(kind),
    })
}

/// Parse the `pathsJson` arg for `pluginCreateManager`: a JSON array of
/// `plugin.json` path strings. `None` when the input is not an array of
/// strings (the callback then returns handle `0`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_path_list(json: &str) -> Option<Vec<PathBuf>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let arr = v.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(PathBuf::from(item.as_str()?));
    }
    Some(out)
}

/// Parse the `slotsJson` arg for `pluginLoadSlots`: a JSON object of
/// `{slot: alias}` with string values. `None` on any other shape.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_slots_map(json: &str) -> Option<HashMap<String, String>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let obj = v.as_object()?;
    let mut out = HashMap::with_capacity(obj.len());
    for (k, val) in obj {
        out.insert(k.clone(), val.as_str()?.to_string());
    }
    Some(out)
}

/// The `load_slots` failure list → JSON array of `{slot, message}`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn slot_errors_json(errs: &[(String, String)]) -> serde_json::Value {
    serde_json::Value::Array(
        errs.iter()
            .map(|(slot, msg)| serde_json::json!({"slot": slot, "message": msg}))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_version_matches_plugin_sdk() {
        // core's `PLUGIN_ABI_VERSION` (plugin_sdk/mod.rs) — the host compat
        // check `pluginGetAbiVersion` surfaces.
        assert_eq!(PLUGIN_ABI_VERSION, 3);
    }

    #[test]
    fn kind_codes_match_repr() {
        // `#[repr(u32)]` enum → the plain integers that cross the boundary.
        assert_eq!(plugin_kind_code(PluginKind::ContextEngine), 1);
        assert_eq!(plugin_kind_code(PluginKind::ToolSearch), 2);
    }

    #[test]
    fn context_result_json_shape() {
        let r = ContextResult {
            stable_prefix: "sys".into(),
            mutable_part: "turn".into(),
            stable_hash: Some("abc".into()),
        };
        let v = context_result_json(&r);
        assert_eq!(v["stable_prefix"], "sys");
        assert_eq!(v["mutable_part"], "turn");
        assert_eq!(v["stable_hash"], "abc");
        // stable_hash absent → JSON null (not a missing key).
        let r2 = ContextResult {
            stable_prefix: String::new(),
            mutable_part: String::new(),
            stable_hash: None,
        };
        assert!(context_result_json(&r2)["stable_hash"].is_null());
    }

    #[test]
    fn parse_path_list_accepts_array_of_strings_only() {
        let ok = parse_path_list(r#"["/a/plugin.json","/b/plugin.json"]"#).unwrap();
        assert_eq!(ok.len(), 2);
        assert_eq!(ok[0], PathBuf::from("/a/plugin.json"));
        // Not an array / non-string element / bad JSON → None.
        assert!(parse_path_list(r#"{"files":[]}"#).is_none());
        assert!(parse_path_list(r#"["/a", 7]"#).is_none());
        assert!(parse_path_list("not json").is_none());
    }

    #[test]
    fn parse_slots_map_accepts_object_of_strings_only() {
        let m = parse_slots_map(r#"{"context_engine":"jiuwen","tool_search":"jiuwen"}"#).unwrap();
        assert_eq!(m.get("context_engine").map(String::as_str), Some("jiuwen"));
        assert!(parse_slots_map(r#"["a"]"#).is_none());
        assert!(parse_slots_map(r#"{"a":1}"#).is_none());
    }

    #[test]
    fn plugin_err_json_has_three_keys_and_code() {
        let s = plugin_err_json("boom", crate::napi_error_codes::ERR_PLUGIN_HANDLE);
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["code"], crate::napi_error_codes::ERR_PLUGIN_HANDLE);
        assert_eq!(v["result_type"], "error");
        assert_eq!(v.as_object().unwrap().len(), 3);
    }

    #[test]
    fn slot_errors_json_is_array() {
        let v = slot_errors_json(&[("context_engine".into(), "unknown plugin".into())]);
        assert_eq!(v.as_array().unwrap().len(), 1);
        assert_eq!(v[0]["slot"], "context_engine");
        assert!(slot_errors_json(&[]).as_array().unwrap().is_empty());
    }

    /// Registry round-trip + clear in a single test (the registries are global,
    /// so touching them from two parallel tests would race).
    #[test]
    fn registries_roundtrip_and_clear() {
        let h = plugin_manager_store(PluginManager::new());
        assert!(plugin_manager_get(h).is_some());
        let (managers, _instances) = clear_plugin_registries();
        assert!(managers >= 1);
        assert!(plugin_manager_get(h).is_none());
        // A removed handle is gone; remove on a missing handle is false.
        assert!(!plugin_manager_remove(h));
        // Instance registry starts empty and clears idempotently.
        let (m2, i2) = clear_plugin_registries();
        assert_eq!(m2, 0);
        assert_eq!(i2, 0);
    }
}

// ============================================================
// OHOS-gated FFI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_plugin_surface {
#![allow(dead_code)]

use super::*;

use crate::napi_error_codes::{ERR_PLUGIN_CALL, ERR_PLUGIN_HANDLE};
use crate::{
    napi_callback_info, napi_create_int64, napi_env, napi_get_cb_info, napi_get_value_int64,
    napi_status, napi_value,
};
use crate::napi_helpers::{extract_string, new_string};

unsafe fn read_args(
    env: napi_env,
    info: napi_callback_info,
    argv: &mut [napi_value],
) -> usize {
    let mut argc: usize = argv.len();
    if napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    ) != napi_status::ok
    {
        return 0;
    }
    argc
}

/// The NAPI void value (`undefined`).
unsafe fn undefined(env: napi_env) -> napi_value {
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// Read a handle arg as `u64` (0 on any failure — a 0 handle is never live).
unsafe fn get_u64(env: napi_env, v: napi_value) -> u64 {
    let mut out: i64 = 0;
    if napi_get_value_int64(env, v, &mut out) != napi_status::ok {
        return 0;
    }
    out as u64
}

/// Read a JSON-encoded `serde_json::Value` arg → JSON string value.
unsafe fn json_string(env: napi_env, v: &serde_json::Value) -> napi_value {
    new_string(env, &serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()))
}

/// `pluginGetAbiVersion() -> number`.
pub unsafe extern "C" fn plugin_get_abi_version_cb(env: napi_env, _info: napi_callback_info) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = napi_create_int64(env, PLUGIN_ABI_VERSION as i64, &mut out);
    out
}

/// `pluginCreateManager(pathsJson) -> handle(number)` (`0` on failure).
pub unsafe extern "C" fn plugin_create_manager_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 1 {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let paths_json = extract_string(env, argv[0]);
    let Some(paths) = parse_path_list(&paths_json) else {
        log::error!("pluginCreateManager: pathsJson must be a JSON array of path strings");
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    };
    match PluginManager::from_config_files(&paths) {
        Ok(m) => {
            let h = plugin_manager_store(m) as i64;
            let _ = napi_create_int64(env, h, &mut out);
        }
        Err(e) => {
            log::error!("pluginCreateManager: {}", e);
            let _ = napi_create_int64(env, 0, &mut out);
        }
    }
    out
}

/// `pluginLoadSlots(managerHandle, slotsJson) -> JSON array of failures`.
pub unsafe extern "C" fn plugin_load_slots_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &plugin_err_json("pluginLoadSlots: missing args", ERR_PLUGIN_HANDLE));
    }
    let h = get_u64(env, argv[0]);
    let slots_json = extract_string(env, argv[1]);
    let Some(manager) = plugin_manager_get(h) else {
        return new_string(env, &plugin_err_json("plugin manager handle not found", ERR_PLUGIN_HANDLE));
    };
    let Some(slots) = parse_slots_map(&slots_json) else {
        return new_string(
            env,
            &plugin_err_json("slotsJson must be a JSON object of {slot: alias}", ERR_PLUGIN_HANDLE),
        );
    };
    let errs: Vec<(String, String)> = {
        let mut m = manager.lock().unwrap();
        m.load_slots(&slots)
            .into_iter()
            .map(|(slot, e)| (slot, e.to_string()))
            .collect()
    };
    json_string(env, &slot_errors_json(&errs))
}

/// `pluginGetExternalLibrary(managerHandle, slot) -> JSON {slot,alias,kind}|{}`.
pub unsafe extern "C" fn plugin_get_external_library_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(
            env,
            &plugin_err_json("pluginGetExternalLibrary: missing args", ERR_PLUGIN_HANDLE),
        );
    }
    let h = get_u64(env, argv[0]);
    let slot = extract_string(env, argv[1]);
    let Some(manager) = plugin_manager_get(h) else {
        return new_string(env, &plugin_err_json("plugin manager handle not found", ERR_PLUGIN_HANDLE));
    };
    let v = {
        let m = manager.lock().unwrap();
        match m.external_library(&slot) {
            Some(lib) => external_library_json(lib.slot(), lib.alias(), lib.kind()),
            None => serde_json::json!({}),
        }
    };
    json_string(env, &v)
}

/// `pluginDestroyManager(managerHandle) -> void`.
pub unsafe extern "C" fn plugin_destroy_manager_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let _ = plugin_manager_remove(get_u64(env, argv[0]));
    }
    undefined(env)
}

/// `pluginCreateInstance(managerHandle, slot) -> handle(number)` (`0` on failure).
pub unsafe extern "C" fn plugin_create_instance_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 2 {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let h = get_u64(env, argv[0]);
    let slot = extract_string(env, argv[1]);
    let Some(manager) = plugin_manager_get(h) else {
        log::error!("pluginCreateInstance: manager handle not found");
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    };
    let created = {
        let m = manager.lock().unwrap();
        m.create_plugin_instance(&slot)
    };
    match created {
        Ok(p) => {
            let ih = plugin_instance_store(p) as i64;
            let _ = napi_create_int64(env, ih, &mut out);
        }
        Err(e) => {
            log::error!("pluginCreateInstance: {}", e);
            let _ = napi_create_int64(env, 0, &mut out);
        }
    }
    out
}

/// `pluginInitializeInstance(instanceHandle, sessionId, modelPolicyJson,
/// userDataRoot) -> JSON` (`{"result_type":"ok"}` or boundary error).
pub unsafe extern "C" fn plugin_initialize_instance_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 4 {
        return new_string(
            env,
            &plugin_err_json("pluginInitializeInstance: missing args", ERR_PLUGIN_HANDLE),
        );
    }
    let h = get_u64(env, argv[0]);
    let session_id = extract_string(env, argv[1]);
    let policy_json = extract_string(env, argv[2]);
    let user_data_root = extract_string(env, argv[3]);
    let Some(instance) = plugin_instance_get(h) else {
        return new_string(env, &plugin_err_json("plugin instance handle not found", ERR_PLUGIN_HANDLE));
    };
    let policy: ModelPolicySnapshot = match serde_json::from_str(&policy_json) {
        Ok(p) => p,
        Err(e) => {
            return new_string(
                env,
                &plugin_err_json(&format!("modelPolicyJson: {e}"), ERR_PLUGIN_CALL),
            )
        }
    };
    let res = {
        let mut p = instance.lock().unwrap();
        p.init_external(&session_id, &policy, PathBuf::from(&user_data_root).as_path())
    };
    match res {
        Ok(()) => new_string(env, r#"{"result_type":"ok"}"#),
        Err(e) => new_string(env, &plugin_err_json(&e.to_string(), ERR_PLUGIN_CALL)),
    }
}

/// `pluginCompact(instanceHandle, input) -> JSON` (ContextResult or error).
pub unsafe extern "C" fn plugin_compact_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &plugin_err_json("pluginCompact: missing args", ERR_PLUGIN_HANDLE));
    }
    let h = get_u64(env, argv[0]);
    let input = extract_string(env, argv[1]);
    let Some(instance) = plugin_instance_get(h) else {
        return new_string(env, &plugin_err_json("plugin instance handle not found", ERR_PLUGIN_HANDLE));
    };
    let res = {
        let p = instance.lock().unwrap();
        match p.as_context_engine() {
            Some(ce) => ce.compact(&input),
            None => {
                return new_string(
                    env,
                    &plugin_err_json("plugin instance is not a context engine", ERR_PLUGIN_CALL),
                )
            }
        }
    };
    match res {
        Ok(cr) => json_string(env, &context_result_json(&cr)),
        Err(e) => new_string(env, &plugin_err_json(&e.to_string(), ERR_PLUGIN_CALL)),
    }
}

/// `pluginAssemble(instanceHandle, input) -> JSON` (ContextResult or error).
pub unsafe extern "C" fn plugin_assemble_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &plugin_err_json("pluginAssemble: missing args", ERR_PLUGIN_HANDLE));
    }
    let h = get_u64(env, argv[0]);
    let input = extract_string(env, argv[1]);
    let Some(instance) = plugin_instance_get(h) else {
        return new_string(env, &plugin_err_json("plugin instance handle not found", ERR_PLUGIN_HANDLE));
    };
    let res = {
        let p = instance.lock().unwrap();
        match p.as_context_engine() {
            Some(ce) => ce.assemble(&input),
            None => {
                return new_string(
                    env,
                    &plugin_err_json("plugin instance is not a context engine", ERR_PLUGIN_CALL),
                )
            }
        }
    };
    match res {
        Ok(cr) => json_string(env, &context_result_json(&cr)),
        Err(e) => new_string(env, &plugin_err_json(&e.to_string(), ERR_PLUGIN_CALL)),
    }
}

/// `pluginSearchTool(instanceHandle, query) -> JSON` (`{"result": "..."}` or error).
pub unsafe extern "C" fn plugin_search_tool_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &plugin_err_json("pluginSearchTool: missing args", ERR_PLUGIN_HANDLE));
    }
    let h = get_u64(env, argv[0]);
    let query = extract_string(env, argv[1]);
    let Some(instance) = plugin_instance_get(h) else {
        return new_string(env, &plugin_err_json("plugin instance handle not found", ERR_PLUGIN_HANDLE));
    };
    let res = {
        let p = instance.lock().unwrap();
        match p.as_tool_search() {
            Some(ts) => ts.tool_search(&query),
            None => {
                return new_string(
                    env,
                    &plugin_err_json("plugin instance is not a tool search", ERR_PLUGIN_CALL),
                )
            }
        }
    };
    match res {
        Ok(s) => json_string(env, &serde_json::json!({ "result": s })),
        Err(e) => new_string(env, &plugin_err_json(&e.to_string(), ERR_PLUGIN_CALL)),
    }
}

/// `pluginDestroyInstance(instanceHandle) -> void`.
pub unsafe extern "C" fn plugin_destroy_instance_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let _ = plugin_instance_remove(get_u64(env, argv[0]));
    }
    undefined(env)
}
} // end mod napi_plugin_surface (ohos-gated)

/// Build the `plugin` property descriptors so `module_init` can register them.
/// Only meaningful under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn plugin_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
        method!("pluginGetAbiVersion", napi_plugin_surface::plugin_get_abi_version_cb),
        method!("pluginCreateManager", napi_plugin_surface::plugin_create_manager_cb),
        method!("pluginLoadSlots", napi_plugin_surface::plugin_load_slots_cb),
        method!(
            "pluginGetExternalLibrary",
            napi_plugin_surface::plugin_get_external_library_cb
        ),
        method!("pluginDestroyManager", napi_plugin_surface::plugin_destroy_manager_cb),
        method!("pluginCreateInstance", napi_plugin_surface::plugin_create_instance_cb),
        method!(
            "pluginInitializeInstance",
            napi_plugin_surface::plugin_initialize_instance_cb
        ),
        method!("pluginCompact", napi_plugin_surface::plugin_compact_cb),
        method!("pluginAssemble", napi_plugin_surface::plugin_assemble_cb),
        method!("pluginSearchTool", napi_plugin_surface::plugin_search_tool_cb),
        method!("pluginDestroyInstance", napi_plugin_surface::plugin_destroy_instance_cb),
    ]
}
