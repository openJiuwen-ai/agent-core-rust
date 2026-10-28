use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{json, Value};

use crate::abi::{OpenJiuwenJsonView, OpenJiuwenStringView, OpenJiuwenTraceCallbacks};

struct TraceCallbackState {
    userdata: *mut c_void,
    flush: crate::abi::OpenJiuwenTraceFlushFn,
    destroy: Option<crate::abi::OpenJiuwenUserdataDestroyFn>,
}

unsafe impl Send for TraceCallbackState {}
unsafe impl Sync for TraceCallbackState {}

impl Drop for TraceCallbackState {
    fn drop(&mut self) {
        if let Some(destroy) = self.destroy {
            unsafe { destroy(self.userdata) };
        }
    }
}

#[derive(Default)]
struct TraceStore {
    task_order: Vec<String>,
    spans: HashMap<String, Vec<Value>>,
    callback: Option<Arc<TraceCallbackState>>,
}

fn store() -> &'static Mutex<TraceStore> {
    static STORE: OnceLock<Mutex<TraceStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(TraceStore::default()))
}

pub fn record_external_span(
    task_id: String,
    trace_id: String,
    name: String,
    start_time_ms: i64,
    end_time_ms: i64,
) -> Result<(), String> {
    if task_id.is_empty() || trace_id.is_empty() || name.is_empty() {
        return Err("task_id, trace_id, and name must not be empty".to_string());
    }
    if end_time_ms < start_time_ms {
        return Err("span end_time_ms must not be earlier than start_time_ms".to_string());
    }
    let span = json!({
        "trace_id": trace_id,
        "invoke_id": trace_id,
        "name": name,
        "start_time": start_time_ms,
        "end_time": end_time_ms,
        "elapsed_time_ms": end_time_ms - start_time_ms,
        "invoke_type": "external",
        "status": "finish"
    });
    let (callback, bytes) = {
        let mut state = store()
            .lock()
            .map_err(|_| "trace store lock poisoned".to_string())?;
        if !state.spans.contains_key(&task_id) {
            state.task_order.push(task_id.clone());
        }
        let callback = state.callback.clone();
        let spans = state.spans.entry(task_id.clone()).or_default();
        spans.push(span);
        let bytes = if callback.is_some() {
            Some(serde_json::to_vec(spans).map_err(|error| error.to_string())?)
        } else {
            None
        };
        (callback, bytes)
    };

    if let (Some(callback), Some(bytes)) = (callback, bytes) {
        unsafe {
            (callback.flush)(
                callback.userdata,
                OpenJiuwenStringView {
                    data: task_id.as_ptr(),
                    size: task_id.len(),
                },
                OpenJiuwenJsonView {
                    data: bytes.as_ptr(),
                    size: bytes.len(),
                },
            );
        }
    }
    Ok(())
}

pub fn list_task_ids(offset: usize, limit: usize) -> Result<Value, String> {
    let state = store()
        .lock()
        .map_err(|_| "trace store lock poisoned".to_string())?;
    let total = state.task_order.len();
    let ids: Vec<_> = state
        .task_order
        .iter()
        .skip(offset)
        .take(if limit == 0 { usize::MAX } else { limit })
        .cloned()
        .collect();
    Ok(json!({"task_ids": ids, "total": total}))
}

pub fn task_spans(task_id: &str) -> Result<Option<Value>, String> {
    let state = store()
        .lock()
        .map_err(|_| "trace store lock poisoned".to_string())?;
    Ok(state.spans.get(task_id).cloned().map(Value::Array))
}

pub fn clear_task(task_id: &str) -> Result<(), String> {
    let mut state = store()
        .lock()
        .map_err(|_| "trace store lock poisoned".to_string())?;
    state.spans.remove(task_id);
    state.task_order.retain(|id| id != task_id);
    Ok(())
}

pub fn register_flusher(callbacks: Option<OpenJiuwenTraceCallbacks>) -> Result<(), String> {
    let mut state = store()
        .lock()
        .map_err(|_| "trace store lock poisoned".to_string())?;
    let callback = callbacks
        .map(|callbacks| -> Result<Arc<TraceCallbackState>, String> {
            let flush = callbacks
                .flush
                .ok_or_else(|| "trace flush callback is null".to_string())?;
            Ok(Arc::new(TraceCallbackState {
                userdata: callbacks.userdata,
                flush,
                destroy: callbacks.destroy,
            }))
        })
        .transpose()?;
    let old = std::mem::replace(&mut state.callback, callback);
    drop(state);
    drop(old);
    Ok(())
}

#[cfg(test)]
pub fn clear_for_test() {
    *store().lock().unwrap() = TraceStore::default();
}
