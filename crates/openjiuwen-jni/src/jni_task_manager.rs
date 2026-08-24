//! JNI bridge for the controller task store (`JniTaskManager`).
//!
//! The task-management behaviour (add/get/update, priority index, parent-child
//! hierarchy, deep-copy snapshots, state persistence) lives in Rust at
//! `openjiuwen_core::controller::modules::task_manager` (`AsyncTaskManager`).
//! The Java `JniTaskManager` / `TaskManager` is a thin delegation shell: it
//! serialises `Task` / `TaskFilter` / `TaskManagerState` / `ControllerConfig`
//! to JSON, calls the native method with a registry handle, and deserialises
//! the result. No behavioural logic lives in Java (core rule: Rust implements
//! behaviour, Java is a thin delegation glue layer).
//!
//! Registry-id model: `nativeCreate` returns a process-unique String id (the
//! Rust side keeps an `Arc<AsyncTaskManager>` in a global registry). All
//! subsequent calls take that id. `nativeDispose` drops the entry.
//!
//! Serde impedance is handled at this boundary (the glue layer's job), NOT by
//! altering core Rust types:
//! * `TaskStatus` - Java enum serialises as `.name()` (`"SUBMITTED"`); Rust's
//!   derives serialise as the PascalCase variant (`"Submitted"`). The bridge
//!   normalises the casing both ways.
//! * `Task.inputs` - Java is `List<Object>` (often raw `Map`s); Rust is
//!   `Vec<DataFrame>` (a `#[serde(tag="type")]` enum). Raw elements are wrapped
//!   as `{"type":"json","data":<elem>}` on the way in and unwrapped on the way
//!   out, preserving the original shape Java stored.
//! * `TaskManagerState.child_to_parent` (Rust) vs `children_to_parent` (Java) -
//!   the key is renamed at the boundary.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::Value;

use openjiuwen_core::controller::config::ControllerConfig;
use openjiuwen_core::controller::modules::task_manager::{AsyncTaskManager, TaskManagerState};
use openjiuwen_core::controller::task::{Task, TaskFilter, TaskStatus};

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniTaskManager";

/// Monotonic handle counter.
static TM_COUNTER: AtomicU64 = AtomicU64::new(1);

lazy_static::lazy_static! {
    static ref TM_REGISTRY: Arc<Mutex<HashMap<String, Arc<AsyncTaskManager>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

fn lookup(handle: &str) -> Option<Arc<AsyncTaskManager>> {
    TM_REGISTRY.lock().unwrap().get(handle).cloned()
}

// ==================== Status casing ====================

/// Parse a status string in any of the wire forms Java may send into the
/// Rust enum. Java's `TaskStatus` can serialise as:
///   - `.name()`           → `"SUBMITTED"`, `"INPUT_REQUIRED"` (UPPER_SNAKE)
///   - `getValue()`        → `"submitted"`, `"input-required"` (kebab)
///   - Jackson default     → `"Submitted"`, `"InputRequired"` (PascalCase)
/// The prior `to_uppercase().replace('-','_')` only handled UPPER_SNAKE and
/// single-word PascalCase; multi-word PascalCase (`InputRequired` →
/// `INPUTREQUIRED`) lost the word boundary and fell through to `Unknown`.
/// Fix: split on camel-case boundaries (lower→Upper transitions) BEFORE
/// uppercasing, so `InputRequired` → `Input_Required` → `INPUT_REQUIRED`.
/// Then compare against each enum's UPPER_SNAKE name. Unknown → `Unknown`.
fn parse_task_status(s: &str) -> TaskStatus {
    // Insert '_' at lower-case → upper-case boundaries so PascalCase words
    // separate (InputRequired -> Input_Required), then normalise separators.
    let mut sep = String::with_capacity(s.len() + 4);
    let trimmed = s.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_ascii_uppercase() && chars[i - 1].is_ascii_lowercase() {
            sep.push('_');
        }
        sep.push(c);
    }
    let norm = sep.to_uppercase().replace('-', "_");
    for ts in [
        TaskStatus::Submitted,
        TaskStatus::Working,
        TaskStatus::Paused,
        TaskStatus::InputRequired,
        TaskStatus::Completed,
        TaskStatus::Canceled,
        TaskStatus::Failed,
        TaskStatus::Waiting,
        TaskStatus::Unknown,
    ] {
        if norm == task_status_java_name(&ts) {
            return ts;
        }
    }
    TaskStatus::Unknown
}

/// Rust serde wire name for a status. `TaskStatus` carries
/// `#[serde(rename_all = "kebab-case")]`, so serde expects/produces the
/// kebab-case `getValue()` form (`"submitted"`, `"input-required"`), NOT the
/// PascalCase variant name. Returning PascalCase (`"Submitted"`) here caused
/// `tm_add_task` to fail with `unknown variant 'Submitted'`. Reuse the enum's
/// own `as_str()` (the single source of truth for the kebab wire form).
fn task_status_rust_name(s: &TaskStatus) -> &'static str {
    s.as_str()
}

/// Java enum constant name (`TaskStatus.name()`) for a status.
fn task_status_java_name(s: &TaskStatus) -> &'static str {
    match s {
        TaskStatus::Submitted => "SUBMITTED",
        TaskStatus::Working => "WORKING",
        TaskStatus::Paused => "PAUSED",
        TaskStatus::InputRequired => "INPUT_REQUIRED",
        TaskStatus::Completed => "COMPLETED",
        TaskStatus::Canceled => "CANCELED",
        TaskStatus::Failed => "FAILED",
        TaskStatus::Waiting => "WAITING",
        TaskStatus::Unknown => "UNKNOWN",
    }
}

// ==================== Task JSON impedance ====================

/// Wrap raw (non-DataFrame-tagged) input elements as `{"type":"json","data":...}`
/// so Rust's `Vec<DataFrame>` can deserialise them.
fn normalize_task_inputs(v: &mut Value) {
    if let Some(arr) = v.as_array_mut() {
        for elem in arr.iter_mut() {
            // DataFrame is `#[serde(tag="type", rename_all="lowercase")]` with
            // variants text/file/json. Only elements already shaped as one of those
            // variants pass through unwrapped; anything else is wrapped as
            // `{"type":"json","data":...}`. The prior `elem.get("type").is_some()`
            // check was too coarse: a matcher ToolCall carries `type:"function"`,
            // which is NOT a DataFrame variant, so it was left raw and failed serde
            // ("unknown variant `function`, expected one of `text`, `file`, `json`").
            if !is_dataframe_tagged(elem) {
                let original = std::mem::take(elem);
                *elem = serde_json::json!({"type": "json", "data": original});
            }
        }
    }
}

/// True if `elem` already carries a valid DataFrame discriminator (`type` is one of
/// text/file/json). Anything else (a ToolCall's `type:"function"`, an Event, a
/// params Map with no `type`, ...) must be Json-wrapped by `normalize_task_inputs`.
fn is_dataframe_tagged(elem: &Value) -> bool {
    matches!(
        elem.get("type").and_then(|t| t.as_str()),
        Some("text") | Some("file") | Some("json")
    )
}

/// Inverse: unwrap `{"type":"json","data":X}` back to `X` so Java receives the
/// original raw shape it stored.
fn denormalize_task_inputs(v: &mut Value) {
    if let Some(arr) = v.as_array_mut() {
        for elem in arr.iter_mut() {
            if let Some(obj) = elem.as_object_mut() {
                if obj.get("type").and_then(|t| t.as_str()) == Some("json") {
                    if let Some(data) = obj.remove("data") {
                        *elem = data;
                    }
                }
            }
        }
    }
}

/// Normalise a Task JSON value from the Java wire form to the Rust serde form
/// (status casing + input wrapping). Java -> Rust.
fn normalize_task_value(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        if let Some(status) = obj
            .get("status")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string())
        {
            let ts = parse_task_status(&status);
            obj.insert(
                "status".to_string(),
                Value::String(task_status_rust_name(&ts).to_string()),
            );
        }
        // Java's Task leaves `inputs` (and sometimes `outputs`) as null when
        // unset; Jackson serialises that as an explicit `"inputs": null`. Rust's
        // `#[serde(default)]` only fires when the field is ABSENT, not when it
        // is explicitly null, so a null would fail deserialisation
        // ("invalid type: null, expected a sequence") and the task would be
        // silently dropped. Strip null collection keys so the default empty
        // Vec applies.
        for key in ["inputs", "outputs"] {
            if obj.get(key).map_or(false, |v| v.is_null()) {
                obj.remove(key);
            }
        }
    }
    if let Some(inputs) = v.get_mut("inputs") {
        normalize_task_inputs(inputs);
    }
}

/// Inverse of `normalize_task_value`. Rust -> Java.
fn denormalize_task_value(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        if let Some(status) = obj
            .get("status")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string())
        {
            let ts = parse_task_status(&status);
            obj.insert(
                "status".to_string(),
                Value::String(task_status_java_name(&ts).to_string()),
            );
        }
    }
    if let Some(inputs) = v.get_mut("inputs") {
        denormalize_task_inputs(inputs);
    }
}

/// Normalise a TaskFilter JSON value from the Java wire form to the Rust serde
/// form. Java -> Rust. The only impedance is the `status` field: Java's
/// `TaskStatus` may serialise as `.name()` (`"SUBMITTED"`) or its `getValue()`
/// (`"submitted"`), while Rust's `TaskStatus` (with `#[serde(rename_all =
/// "kebab-case")]`) expects the kebab form (`"submitted"`, `"input-required"`).
/// `task_status_rust_name` returns that kebab form. Without this normalisation
/// a status-bearing filter fails to deserialise, `getTask`/`removeTask` fall
/// back to `TaskFilter::default()` (status=None), and `candidate_ids` returns
/// an empty set - so a `getTask(byStatus(SUBMITTED))` scan (used by the
/// scheduler loop) would silently find no tasks.
fn normalize_task_filter(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        if let Some(status) = obj
            .get("status")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string())
        {
            let ts = parse_task_status(&status);
            obj.insert(
                "status".to_string(),
                Value::String(task_status_rust_name(&ts).to_string()),
            );
        }
    }
}

// ==================== TaskManagerState key impedance ====================

/// Java -> Rust: rename `children_to_parent` -> `child_to_parent` and
/// normalise embedded tasks.
fn normalize_state_value(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        if let Some(cp) = obj.remove("children_to_parent") {
            obj.insert("child_to_parent".to_string(), cp);
        }
        if let Some(tasks) = obj.get_mut("tasks").and_then(|t| t.as_object_mut()) {
            for (_, tv) in tasks.iter_mut() {
                normalize_task_value(tv);
            }
        }
    }
}

/// Rust -> Java: rename `child_to_parent` -> `children_to_parent` and
/// denormalise embedded tasks.
fn denormalize_state_value(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        if let Some(cp) = obj.remove("child_to_parent") {
            obj.insert("children_to_parent".to_string(), cp);
        }
        if let Some(tasks) = obj.get_mut("tasks").and_then(|t| t.as_object_mut()) {
            for (_, tv) in tasks.iter_mut() {
                denormalize_task_value(tv);
            }
        }
    }
}

// ==================== Native methods ====================

/// `nativeCreate(String configJson) -> String handle`
#[no_mangle]
pub extern "system" fn tm_native_create(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let cfg_str = extract_jstring(&mut env, config_json);
    let config: ControllerConfig = if cfg_str.is_empty() {
        ControllerConfig::default()
    } else {
        serde_json::from_str(&cfg_str).unwrap_or_default()
    };
    let mgr = AsyncTaskManager::new(config);
    let handle = format!("tm_{}", TM_COUNTER.fetch_add(1, Ordering::SeqCst));
    TM_REGISTRY
        .lock()
        .unwrap()
        .insert(handle.clone(), Arc::new(mgr));
    new_jstring(&mut env, &handle)
}

/// `nativeDispose(String handle)`
#[no_mangle]
pub extern "system" fn tm_native_dispose(mut env: JNIEnv, _class: JClass, handle: JString) {
    let h = extract_jstring(&mut env, handle);
    TM_REGISTRY.lock().unwrap().remove(&h);
}

/// `nativeAddTask(String handle, String taskJson)`
#[no_mangle]
pub extern "system" fn tm_native_add_task(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    task_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let tstr = extract_jstring(&mut env, task_json);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => {
            log::error!("tm_add_task: handle {} not found", h);
            return;
        }
    };
    let mut val: Value = if tstr.is_empty() {
        Value::Null
    } else {
        match serde_json::from_str(&tstr) {
            Ok(v) => v,
            Err(e) => {
                log::error!("tm_add_task: parse task json failed: {}", e);
                return;
            }
        }
    };
    normalize_task_value(&mut val);
    let task: Task = match serde_json::from_value(val) {
        Ok(t) => t,
        Err(e) => {
            log::error!("tm_add_task: deserialize task failed: {}", e);
            return;
        }
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        if let Err(e) = mgr.add_task(task).await {
            log::error!("tm_add_task: rust add_task failed: {}", e);
        }
    });
}

/// `nativeGetTask(String handle, String filterJson) -> String tasksJson`
#[no_mangle]
pub extern "system" fn tm_native_get_task(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    filter_json: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let fstr = extract_jstring(&mut env, filter_json);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => return new_jstring(&mut env, "[]"),
    };
    let filter: TaskFilter = if fstr.is_empty() {
        TaskFilter::default()
    } else {
        let mut val: Value = serde_json::from_str(&fstr).unwrap_or(Value::Null);
        normalize_task_filter(&mut val);
        serde_json::from_value(val).unwrap_or_default()
    };
    let tasks = crate::TOKIO_RUNTIME.block_on(async move { mgr.get_task(&filter).await });
    let tasks = tasks.unwrap_or_else(|e| {
        log::warn!("native_get_task: get_task failed: {}", e);
        Vec::new()
    });
    let mut arr: Vec<Value> = Vec::with_capacity(tasks.len());
    for t in tasks {
        let mut val = serde_json::to_value(&t).unwrap_or(Value::Null);
        denormalize_task_value(&mut val);
        arr.push(val);
    }
    new_jstring(
        &mut env,
        &serde_json::to_string(&arr).unwrap_or_else(|_| "[]".to_string()),
    )
}

/// `nativeRemoveTask(String handle, String filterJson)` - remove matching tasks.
///
/// Drives `AsyncTaskManager::remove_task`. The removed `Vec<Task>` is dropped: the
/// Java `TaskManager.removeTask` returns void (the production callers
/// `CockpitController.cleanupTask`/`cleanupSession` only need the side effect of
/// eviction, not the returned tasks).
#[no_mangle]
pub extern "system" fn tm_native_remove_task(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    filter_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let fstr = extract_jstring(&mut env, filter_json);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => return,
    };
    let filter: TaskFilter = if fstr.is_empty() {
        TaskFilter::default()
    } else {
        let mut val: Value = serde_json::from_str(&fstr).unwrap_or(Value::Null);
        normalize_task_filter(&mut val);
        serde_json::from_value(val).unwrap_or_default()
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        let _ = mgr.remove_task(&filter).await;
    });
}

/// `nativeUpdateTaskStatus(String handle, String taskId, String newStatus)`
#[no_mangle]
pub extern "system" fn tm_native_update_task_status(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    task_id: JString,
    new_status: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let tid = extract_jstring(&mut env, task_id);
    let sstr = extract_jstring(&mut env, new_status);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => return,
    };
    let status = parse_task_status(&sstr);
    crate::TOKIO_RUNTIME.block_on(async move {
        mgr.update_task_status(&tid, status, None).await;
    });
}

/// `nativeUpdateTaskStatusWithErr(String handle, String taskId, String newStatus, String errorMessage)`
#[no_mangle]
pub extern "system" fn tm_native_update_task_status_with_err(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    task_id: JString,
    new_status: JString,
    error_message: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let tid = extract_jstring(&mut env, task_id);
    let sstr = extract_jstring(&mut env, new_status);
    let emsg = extract_jstring(&mut env, error_message);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => return,
    };
    let status = parse_task_status(&sstr);
    let err_ref = if emsg.is_empty() {
        None
    } else {
        Some(emsg.as_str())
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        mgr.update_task_status(&tid, status, err_ref).await;
    });
}

/// `nativeGetState(String handle) -> String stateJson`
#[no_mangle]
pub extern "system" fn tm_native_get_state(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => return new_jstring(&mut env, "{}"),
    };
    let state = crate::TOKIO_RUNTIME.block_on(async move { mgr.get_state().await });
    let mut val = serde_json::to_value(&state).unwrap_or(Value::Null);
    denormalize_state_value(&mut val);
    new_jstring(&mut env, &val.to_string())
}

/// `nativeLoadState(String handle, String stateJson)`
#[no_mangle]
pub extern "system" fn tm_native_load_state(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    state_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let sstr = extract_jstring(&mut env, state_json);
    let mgr = match lookup(&h) {
        Some(m) => m,
        None => return,
    };
    let mut val: Value = if sstr.is_empty() {
        Value::Null
    } else {
        match serde_json::from_str(&sstr) {
            Ok(v) => v,
            Err(e) => {
                log::error!("tm_load_state: parse state json failed: {}", e);
                return;
            }
        }
    };
    normalize_state_value(&mut val);
    let state: TaskManagerState = match serde_json::from_value(val) {
        Ok(s) => s,
        Err(e) => {
            log::error!("tm_load_state: deserialize state failed: {}", e);
            return;
        }
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        mgr.load_state(state).await;
    });
}

/// Register JniTaskManager native methods - called from JNI_OnLoad.
pub fn register_task_manager_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: tm_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDispose"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: tm_native_dispose as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAddTask"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: tm_native_add_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetTask"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: tm_native_get_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRemoveTask"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: tm_native_remove_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeUpdateTaskStatus"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: tm_native_update_task_status as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeUpdateTaskStatusWithErr"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: tm_native_update_task_status_with_err as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetState"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: tm_native_get_state as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeLoadState"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: tm_native_load_state as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniTaskManager native methods: {}", e));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_wraps_tool_call_as_json_dataframe() {
        // A matcher ToolCall carries type:"function" - NOT a DataFrame variant.
        // It must be wrapped so Vec<DataFrame> can hold it.
        let mut v = json!({
            "session_id": "s1",
            "task_id": "t1",
            "task_type": "car_control",
            "inputs": [
                {"id": "car_control_matcher", "type": "function", "name": "car_control", "arguments": "{\"action\":\"open\"}"}
            ]
        });
        normalize_task_value(&mut v);
        let inputs = v.get("inputs").unwrap().as_array().unwrap();
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0]["type"], "json");
        // original ToolCall preserved inside data
        assert_eq!(inputs[0]["data"]["type"], "function");
        assert_eq!(inputs[0]["data"]["name"], "car_control");
        // and it now deserialises into a Task
        let task: Task = serde_json::from_value(v).expect("task must deserialize");
        assert_eq!(task.inputs.len(), 1);
    }

    #[test]
    fn normalize_passes_through_text_dataframe() {
        let mut v = json!({"inputs": [{"type": "text", "text": "hello"}]});
        normalize_task_value(&mut v);
        let inputs = v.get("inputs").unwrap().as_array().unwrap();
        assert_eq!(inputs[0]["type"], "text");
        assert_eq!(inputs[0]["text"], "hello");
    }

    #[test]
    fn normalize_wraps_typeless_map() {
        // matchResult.params() is a Map with no type field.
        let mut v = json!({"inputs": [{"action": "open", "target": "window"}]});
        normalize_task_value(&mut v);
        let inputs = v.get("inputs").unwrap().as_array().unwrap();
        assert_eq!(inputs[0]["type"], "json");
        assert_eq!(inputs[0]["data"]["action"], "open");
    }

    #[test]
    fn denormalize_round_trips_tool_call() {
        let mut v = json!({
            "inputs": [{"id": "m", "type": "function", "name": "car_control", "arguments": "{}"}]
        });
        normalize_task_value(&mut v);
        // simulate Rust -> Java: unwrap json back to the raw ToolCall shape
        if let Some(inputs) = v.get_mut("inputs") {
            denormalize_task_inputs(inputs);
        }
        let inputs = v.get("inputs").unwrap().as_array().unwrap();
        assert_eq!(inputs[0]["type"], "function");
        assert_eq!(inputs[0]["name"], "car_control");
    }

    /// Regression for the production crash: `tm_add_task` received a task whose
    /// `status` was the Java PascalCase/UPPER name (`"Submitted"` / `"SUBMITTED"`)
    /// and `normalize_task_value` rewrote it to the PascalCase variant name
    /// (`"Submitted"`), but `TaskStatus` carries `#[serde(rename_all =
    /// "kebab-case")]` so serde rejected it with
    /// `unknown variant 'Submitted', expected ... 'submitted' ...`.
    /// After the fix, normalize must yield the kebab form so the task
    /// deserialises. Reproduces the exact JSON shape seen at
    /// 2026-07-28 11:22:15Z in logs/system.log.
    #[test]
    fn normalize_status_kebab_enables_deserialize() {
        for raw in [
            "SUBMITTED",
            "submitted",
            "Submitted",
            "input-required",
            "INPUT_REQUIRED",
            "InputRequired",
        ] {
            let mut v = json!({
                "session_id": "s1",
                "task_id": "t1",
                "task_type": "navi",
                "status": raw,
            });
            normalize_task_value(&mut v);
            let task: Task = serde_json::from_value(v.clone()).unwrap_or_else(|e| {
                panic!(
                    "status=\"{raw}\" normalized to {} but failed: {e}",
                    v["status"]
                )
            });
            assert_ne!(
                task.status,
                TaskStatus::Unknown,
                "status=\"{raw}\" should not map to Unknown"
            );
        }
        // the kebab form must be exactly what serde emits (round-trip check)
        let mut v = json!({"status": "SUBMITTED"});
        normalize_task_value(&mut v);
        assert_eq!(v["status"], "submitted");
    }
}
