//! Callback-driven component abstraction.
//!
//! `openjiuwen-core` has no `Component` type: the workflow module is an
//! interface sink only, and the graph/workflow *engines* were deliberately left
//! in Java (`core-rust-sink` R-2/R-3). The old C++ `jiuwen_core` exposed a
//! `Component` base class whose state lives in a C++ vtable; a C ABI cannot
//! reproduce a C++ vtable layout, so the capability is re-expressed the standard
//! C way: an explicit **struct of function pointers** plus an opaque
//! `userdata` pointer.
//!
//! The mapping from the C++ surface is:
//!
//! | C++ `Component` virtual | C ABI field |
//! |---|---|
//! | `Run(input, context)` | [`OpenJiuwenComponentCallbacks::run`] |
//! | `ProcessStreamInput(input)` | [`OpenJiuwenComponentCallbacks::process_stream_input`] |
//! | `GetStreamFilter()` | [`OpenJiuwenComponentCallbacks::get_stream_filter`] |
//! | `NotifyCancel()` | [`OpenJiuwenComponentCallbacks::notify_cancel`] |
//! | `NotifyTimeout(ms)` | [`OpenJiuwenComponentCallbacks::notify_timeout`] |
//! | destructor | [`OpenJiuwenComponentCallbacks::destroy`] |
//!
//! # Why `run` is the important one
//!
//! `Run` is the workflow-node execution entry, and it is the *only* virtual that
//! concrete components actually override. The other four have definitions in the
//! library and are inherited untouched.
//!
//! That asymmetry makes `Run` easy to miss when the surface is reconstructed
//! from **undefined symbols**: an overridden virtual is not an undefined
//! reference (the derived vtable slot points at the caller's own code), so it
//! never shows up in that evidence, while the four inherited defaults do. A
//! symbol-based gap list therefore reports the four unused defaults and silently
//! drops `Run`. At least one of `run` / `process_stream_input` must be set, and
//! the workflow engine prefers `run`.
//!
//! Ownership mirrors [`crate::callback_tool::CallbackTool`]: the callbacks struct
//! is `Copy` and carries a raw `userdata` pointer; the handle owns an
//! `Arc<ComponentState>` whose `Drop` invokes `destroy` exactly once.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::Value;

use crate::abi::{
    clear_error, free_owned_json, take_owned_json, OpenJiuwenComponentCallbacks,
    OpenJiuwenComponentFilterFn, OpenJiuwenComponentNotifyCancelFn,
    OpenJiuwenComponentNotifyTimeoutFn, OpenJiuwenComponentProcessFn, OpenJiuwenComponentRunFn,
    OpenJiuwenError, OpenJiuwenJsonView, OpenJiuwenOwnedJson, OpenJiuwenUserdataDestroyFn,
    STATUS_OK,
};

/// Shared, ref-counted state behind an [`OpenJiuwenComponent`] handle.
///
/// Holds the C function pointers and is `Send + Sync` by assertion: the ABI
/// contract is that the callbacks are callable from any worker thread. The
/// `Drop` impl is the single place `destroy` runs.
pub struct ComponentState {
    userdata: *mut c_void,
    run: Option<OpenJiuwenComponentRunFn>,
    process_stream_input: Option<OpenJiuwenComponentProcessFn>,
    get_stream_filter: Option<OpenJiuwenComponentFilterFn>,
    notify_cancel: Option<OpenJiuwenComponentNotifyCancelFn>,
    notify_timeout: Option<OpenJiuwenComponentNotifyTimeoutFn>,
    destroy: Option<OpenJiuwenUserdataDestroyFn>,
    /// Total `run` invocations (diagnostics / smoke tests).
    runs: AtomicU64,
    /// Total `process_stream_input` invocations (diagnostics / smoke tests).
    invocations: AtomicU64,
}

// SAFETY: the C ABI contract states the callbacks (and `userdata`) may be
// invoked from any thread; nothing in this struct is thread-affine.
unsafe impl Send for ComponentState {}
unsafe impl Sync for ComponentState {}

impl Drop for ComponentState {
    fn drop(&mut self) {
        if let Some(destroy) = self.destroy {
            // SAFETY: `destroy` was supplied by the owner of `userdata`, and
            // `Drop` runs exactly once.
            unsafe { destroy(self.userdata) };
        }
    }
}

/// C ABI handle for a callback-driven workflow component.
pub struct OpenJiuwenComponent {
    id: String,
    name: String,
    kind: String,
    state: Arc<ComponentState>,
}

impl OpenJiuwenComponent {
    /// Build a handle from a C callbacks struct. Returns the handle so the
    /// caller keeps `destroy` ownership semantics: dropping it (or the last
    /// `Arc` clone) runs `destroy`.
    ///
    /// Requires at least one of `run` / `process_stream_input` — a component that
    /// can neither execute a node nor process a stream has no behaviour to bind.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        kind: impl Into<String>,
        callbacks: OpenJiuwenComponentCallbacks,
    ) -> Result<Self, String> {
        let id = id.into();
        if id.is_empty() {
            return Err("component id must not be empty".to_string());
        }
        if callbacks.run.is_none() && callbacks.process_stream_input.is_none() {
            return Err(
                "component has neither a run nor a process_stream_input callback".to_string(),
            );
        }
        let name = name.into();
        let kind = kind.into();
        Ok(Self {
            id,
            name,
            kind,
            state: Arc::new(ComponentState {
                userdata: callbacks.userdata,
                run: callbacks.run,
                process_stream_input: callbacks.process_stream_input,
                get_stream_filter: callbacks.get_stream_filter,
                notify_cancel: callbacks.notify_cancel,
                notify_timeout: callbacks.notify_timeout,
                destroy: callbacks.destroy,
                runs: AtomicU64::new(0),
                invocations: AtomicU64::new(0),
            }),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// Number of `process_stream_input` invocations so far.
    pub fn invocations(&self) -> u64 {
        self.state.invocations.load(Ordering::SeqCst)
    }

    /// Number of `run` invocations so far.
    pub fn runs(&self) -> u64 {
        self.state.runs.load(Ordering::SeqCst)
    }

    /// Whether this component supplies the primary `Component::Run` entry.
    pub fn has_run(&self) -> bool {
        self.state.run.is_some()
    }

    /// Invoke `Run` — the workflow-node execution entry. Mirrors the C++
    /// virtual's `ComponentIOInfos -> ComponentResult` JSON contract.
    pub fn run(&self, input: &Value) -> Result<Value, String> {
        let Some(callback) = self.state.run else {
            return Err(format!(
                "component '{}' has no run callback (process_stream_input only)",
                self.id
            ));
        };
        self.state.runs.fetch_add(1, Ordering::SeqCst);
        let state = &self.state;
        call_json(
            |view, output, error| unsafe { callback(state.userdata, view, output, error) },
            input,
            "run",
        )
    }

    /// Execute this component as a workflow node: prefer the primary `run`
    /// entry, fall back to `process_stream_input` for components that were
    /// migrated onto the streaming-only shape.
    pub fn invoke_node(&self, input: &Value) -> Result<Value, String> {
        if self.state.run.is_some() {
            self.run(input)
        } else {
            self.process_stream_input(input)
        }
    }

    /// Invoke `ProcessStreamInput`. Mirrors the C++ virtual's `input -> output`
    /// JSON contract. When the component does not supply it (the common case for
    /// components that only override `Run`) the input passes through unchanged,
    /// matching the "inherited default" role the C++ base class played.
    pub fn process_stream_input(&self, input: &Value) -> Result<Value, String> {
        let Some(callback) = self.state.process_stream_input else {
            return Ok(input.clone());
        };
        self.state.invocations.fetch_add(1, Ordering::SeqCst);
        let state = &self.state;
        call_json(
            |view, output, error| unsafe { callback(state.userdata, view, output, error) },
            input,
            "process_stream_input",
        )
    }

    /// Invoke `GetStreamFilter`. `None` when the component does not override it
    /// (the C++ base class returns an empty filter, so `Null` is the analogue).
    pub fn stream_filter(&self) -> Result<Value, String> {
        let Some(callback) = self.state.get_stream_filter else {
            return Ok(Value::Null);
        };
        let state = &self.state;
        call_json_void(
            |output, error| unsafe { callback(state.userdata, output, error) },
            "get_stream_filter",
        )
    }

    /// Invoke `NotifyCancel`. A missing callback is a no-op success.
    pub fn notify_cancel(&self) -> Result<(), String> {
        let Some(callback) = self.state.notify_cancel else {
            return Ok(());
        };
        let state = &self.state;
        call_ack(
            |error| unsafe { callback(state.userdata, error) },
            "notify_cancel",
        )
    }

    /// Invoke `NotifyTimeout(ms)`. A missing callback is a no-op success.
    pub fn notify_timeout(&self, timeout_ms: i64) -> Result<(), String> {
        let Some(callback) = self.state.notify_timeout else {
            return Ok(());
        };
        let state = &self.state;
        call_ack(
            |error| unsafe { callback(state.userdata, timeout_ms, error) },
            "notify_timeout",
        )
    }

    /// Serialize a diagnostic view of this component (used by
    /// `openjiuwen_resource_list_components`).
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind,
            "has_run": self.state.run.is_some(),
            "has_process_stream_input": self.state.process_stream_input.is_some(),
            "has_stream_filter": self.state.get_stream_filter.is_some(),
            "has_notify_cancel": self.state.notify_cancel.is_some(),
            "has_notify_timeout": self.state.notify_timeout.is_some(),
            "runs": self.runs(),
            "invocations": self.invocations(),
        })
    }
}

/// Invoke an `input -> output` C callback and decode the returned JSON.
fn call_json<F>(invoke: F, input: &Value, what: &str) -> Result<Value, String>
where
    F: FnOnce(OpenJiuwenJsonView, *mut OpenJiuwenOwnedJson, *mut OpenJiuwenError) -> i32,
{
    let bytes = serde_json::to_vec(input).map_err(|e| e.to_string())?;
    let view = OpenJiuwenJsonView {
        data: bytes.as_ptr(),
        size: bytes.len(),
    };
    let mut output = OpenJiuwenOwnedJson::default();
    let mut error = OpenJiuwenError::default();
    let status = invoke(view, &mut output, &mut error);
    if status != STATUS_OK {
        let message = unsafe { error_message(&mut error) }
            .unwrap_or_else(|| format!("C/C++ component {what} failed with status {status}"));
        unsafe { free_owned_json(&mut output) };
        return Err(message);
    }
    let bytes = unsafe { take_owned_json(&mut output) };
    unsafe { clear_error(&mut error) };
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("C/C++ component {what} returned invalid JSON: {e}"))
}

/// Invoke an `() -> output` C callback and decode the returned JSON.
fn call_json_void<F>(invoke: F, what: &str) -> Result<Value, String>
where
    F: FnOnce(*mut OpenJiuwenOwnedJson, *mut OpenJiuwenError) -> i32,
{
    let mut output = OpenJiuwenOwnedJson::default();
    let mut error = OpenJiuwenError::default();
    let status = invoke(&mut output, &mut error);
    if status != STATUS_OK {
        let message = unsafe { error_message(&mut error) }
            .unwrap_or_else(|| format!("C/C++ component {what} failed with status {status}"));
        unsafe { free_owned_json(&mut output) };
        return Err(message);
    }
    let bytes = unsafe { take_owned_json(&mut output) };
    unsafe { clear_error(&mut error) };
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("C/C++ component {what} returned invalid JSON: {e}"))
}

/// Invoke a `() -> ack` C callback.
fn call_ack<F>(invoke: F, what: &str) -> Result<(), String>
where
    F: FnOnce(*mut OpenJiuwenError) -> i32,
{
    let mut error = OpenJiuwenError::default();
    let status = invoke(&mut error);
    if status != STATUS_OK {
        let message = unsafe { error_message(&mut error) }
            .unwrap_or_else(|| format!("C/C++ component {what} failed with status {status}"));
        return Err(message);
    }
    unsafe { clear_error(&mut error) };
    Ok(())
}

/// Read + clear an `openjiuwen_error` spoken by a C callback.
unsafe fn error_message(error: &mut OpenJiuwenError) -> Option<String> {
    let message = if error.message.data.is_null() {
        None
    } else {
        let slice = std::slice::from_raw_parts(error.message.data, error.message.size);
        Some(String::from_utf8_lossy(slice).into_owned())
    };
    clear_error(error);
    free_owned_json(&mut error.details);
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::owned_json;
    use std::sync::atomic::AtomicUsize;

    struct TestState {
        runs: Arc<AtomicUsize>,
        calls: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
        cancels: Arc<AtomicUsize>,
        timeouts: Arc<AtomicUsize>,
    }

    unsafe extern "C" fn run(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let state = &*(userdata as *const TestState);
        state.runs.fetch_add(1, Ordering::SeqCst);
        let input = std::slice::from_raw_parts(input.data, input.size);
        let input: Value = serde_json::from_slice(input).unwrap();
        *output = owned_json(&serde_json::json!({"ran_on": input})).unwrap();
        STATUS_OK
    }

    unsafe extern "C" fn process(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let state = &*(userdata as *const TestState);
        state.calls.fetch_add(1, Ordering::SeqCst);
        let input = std::slice::from_raw_parts(input.data, input.size);
        let input: Value = serde_json::from_slice(input).unwrap();
        *output = owned_json(&serde_json::json!({"seen": input})).unwrap();
        STATUS_OK
    }

    unsafe extern "C" fn filter(
        _userdata: *mut c_void,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        *output = owned_json(&serde_json::json!(["chunk"])).unwrap();
        STATUS_OK
    }

    unsafe extern "C" fn cancel(userdata: *mut c_void, _error: *mut OpenJiuwenError) -> i32 {
        let state = &*(userdata as *const TestState);
        state.cancels.fetch_add(1, Ordering::SeqCst);
        STATUS_OK
    }

    unsafe extern "C" fn timeout(
        userdata: *mut c_void,
        timeout_ms: i64,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let state = &*(userdata as *const TestState);
        assert_eq!(timeout_ms, 250);
        state.timeouts.fetch_add(1, Ordering::SeqCst);
        STATUS_OK
    }

    unsafe extern "C" fn destroy(userdata: *mut c_void) {
        let state = Box::from_raw(userdata as *mut TestState);
        state.drops.fetch_add(1, Ordering::SeqCst);
    }

    struct Fixture {
        component: OpenJiuwenComponent,
        runs: Arc<AtomicUsize>,
        calls: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
        cancels: Arc<AtomicUsize>,
        timeouts: Arc<AtomicUsize>,
    }

    /// Full surface: `run` + `process_stream_input` + filter + cancel + timeout.
    fn make() -> Fixture {
        let runs = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let cancels = Arc::new(AtomicUsize::new(0));
        let timeouts = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(TestState {
            runs: runs.clone(),
            calls: calls.clone(),
            drops: drops.clone(),
            cancels: cancels.clone(),
            timeouts: timeouts.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata,
            run: Some(run),
            process_stream_input: Some(process),
            get_stream_filter: Some(filter),
            notify_cancel: Some(cancel),
            notify_timeout: Some(timeout),
            destroy: Some(destroy),
        };
        let component =
            OpenJiuwenComponent::new("screen-obs", "screen-obs", "component", callbacks).unwrap();
        Fixture {
            component,
            runs,
            calls,
            drops,
            cancels,
            timeouts,
        }
    }

    #[test]
    fn component_full_surface_and_destroy_once() {
        let f = make();
        let out = f
            .component
            .run(&serde_json::json!({"node": "perceive"}))
            .unwrap();
        assert_eq!(out, serde_json::json!({"ran_on": {"node": "perceive"}}));
        let out = f
            .component
            .process_stream_input(&serde_json::json!({"frame": 1}))
            .unwrap();
        assert_eq!(out, serde_json::json!({"seen": {"frame": 1}}));
        assert_eq!(
            f.component.stream_filter().unwrap(),
            serde_json::json!(["chunk"])
        );
        f.component.notify_cancel().unwrap();
        f.component.notify_timeout(250).unwrap();

        assert_eq!(f.runs.load(Ordering::SeqCst), 1);
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
        assert_eq!(f.cancels.load(Ordering::SeqCst), 1);
        assert_eq!(f.timeouts.load(Ordering::SeqCst), 1);
        assert_eq!(f.component.runs(), 1);
        assert_eq!(f.component.invocations(), 1);
        assert_eq!(f.drops.load(Ordering::SeqCst), 0, "destroy only on drop");
        drop(f.component);
        assert_eq!(f.drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn optional_callbacks_default_to_noop() {
        struct Empty;
        unsafe extern "C" fn process(
            _userdata: *mut c_void,
            _input: OpenJiuwenJsonView,
            output: *mut OpenJiuwenOwnedJson,
            _error: *mut OpenJiuwenError,
        ) -> i32 {
            *output = owned_json(&serde_json::json!(null)).unwrap();
            STATUS_OK
        }
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata: std::ptr::null_mut::<c_void>(),
            run: None,
            process_stream_input: Some(process),
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        let component = OpenJiuwenComponent::new("c", "", "component", callbacks).unwrap();
        assert_eq!(component.stream_filter().unwrap(), Value::Null);
        component.notify_cancel().unwrap();
        component.notify_timeout(1).unwrap();
        assert!(!component.to_json()["has_stream_filter"].as_bool().unwrap());
        assert!(!component.has_run());
        let _ = std::mem::size_of::<Empty>();
    }

    /// The tvservice shape: a component that only overrides `Run`.
    #[test]
    fn run_only_component_is_accepted_and_stream_input_passes_through() {
        unsafe extern "C" fn run_only(
            _userdata: *mut c_void,
            input: OpenJiuwenJsonView,
            output: *mut OpenJiuwenOwnedJson,
            _error: *mut OpenJiuwenError,
        ) -> i32 {
            let input = std::slice::from_raw_parts(input.data, input.size);
            let input: Value = serde_json::from_slice(input).unwrap();
            *output = owned_json(&serde_json::json!({"ok": input})).unwrap();
            STATUS_OK
        }

        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata: std::ptr::null_mut::<c_void>(),
            run: Some(run_only),
            process_stream_input: None,
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        let component = OpenJiuwenComponent::new("perceive", "perceive", "component", callbacks)
            .expect("run-only component must be accepted");

        let input = serde_json::json!({"input": {"frame": 7}, "_config": {}});
        assert_eq!(
            component.invoke_node(&input).unwrap(),
            serde_json::json!({"ok": input})
        );
        // No streaming override: the inherited default is identity.
        assert_eq!(
            component.process_stream_input(&input).unwrap(),
            input,
            "absent process_stream_input must pass the payload through"
        );
        assert_eq!(component.to_json()["has_run"], serde_json::json!(true));
    }

    /// Backwards compatibility: a streaming-only component still executes as a
    /// node via the fallback.
    #[test]
    fn process_only_component_still_executes_as_a_node() {
        let f = make();
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata: f.component.state.userdata,
            run: None,
            process_stream_input: Some(process),
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        let streaming = OpenJiuwenComponent::new("legacy", "", "component", callbacks).unwrap();
        let out = streaming
            .invoke_node(&serde_json::json!({"frame": 9}))
            .unwrap();
        assert_eq!(out, serde_json::json!({"seen": {"frame": 9}}));
        assert!(streaming.run(&serde_json::json!({})).is_err());
        // Keep the fixture's allocation alive so the shared userdata stays valid.
        std::mem::forget(f.component);
    }

    #[test]
    fn component_without_any_entry_is_rejected() {
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata: std::ptr::null_mut::<c_void>(),
            run: None,
            process_stream_input: None,
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        assert!(OpenJiuwenComponent::new("c", "", "component", callbacks).is_err());
    }
}
