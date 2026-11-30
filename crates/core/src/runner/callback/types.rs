//! Callback framework data types — enums + POJO-style structs.
//!
//! Mirrors `com.openjiuwen.core.runner.callback`:
//! - [`HookType`] / [`ChainAction`] / [`FilterAction`] — value enums
//!   (java `getValue()` → rust `as_str()`; lowercase string parity preserved).
//! - [`CallbackInfo`] — registered-callback metadata (rust `Serialize` so
//!   [`crate::runner::callback::framework`] can `save_state`).
//! - [`CallbackMetrics`] — synchronized execution stats (`Mutex`-guarded).
//! - [`FilterResult`] — builder-pattern result returned by event filters.
//! - [`ChainResult`] / [`ChainContext`] — chain execution outcome + shared
//!   state.
//!
//! ## Callback function signature
//!
//! Java `Function<Map<String, Object>, Object>` becomes
//! [`Callback`]: an `Arc<dyn Fn(HashMap<String, Value>) -> Value + Send + Sync>`.
//! Positional `Object[] args` ride under key `"_args"` as `Value::Array`; the
//! `_error` / `_results` / `_last_result` / `_chain_context` keys are mirrored
//! for hook/error/chain plumbing (the chain context itself is passed by-ref
//! through a `_chain_context_ptr` side-table because `ChainContext` is not
//! `Clone` and cannot live inside a `Value`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use parking_or_std::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Alias re-export so the rest of the crate can `use crate::runner::callback::types::Mutex`.
#[allow(unused_imports)]
pub(crate) use parking_or_std::*;

use crate::common::exception::BaseError;

/// A registered callback: takes a kwargs map (with positional args under
/// `"_args"`), returns a result value. The `Arc<dyn Fn ...>` shape mirrors
/// java's `Function<Map<String,Object>, Object>` (object-safe, shareable
/// across threads).
pub type Callback = Arc<dyn Fn(HashMap<String, Value>) -> Value + Send + Sync>;

/// Rollback handler invoked (reverse order) when a chain aborts. Mirrors
/// java `Consumer<ChainContext>`.
pub type RollbackHandler = Arc<dyn Fn(&ChainContext) + Send + Sync>;

/// Error handler invoked when a callback in a chain throws. Mirrors java
/// `Function<ExceptionContext, Object>`; receives the captured error string
/// and a context reference, returns an optional recovery value.
pub type ErrorHandler = Arc<dyn Fn(&ExceptionContext) -> Option<Value> + Send + Sync>;

/// Lifecycle hook: `Consumer<Map<String,Object>>`.
pub type Hook = Arc<dyn Fn(HashMap<String, Value>) + Send + Sync>;

// =========================================================================
// Enums
// =========================================================================

/// Types of hooks that can be registered for lifecycle events.
///
/// Mirrors java `HookType` (BEFORE/AFTER/ERROR/CLEANUP). `as_str()` returns
/// the lowercase string value java carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookType {
    Before,
    After,
    Error,
    Cleanup,
}

impl HookType {
    pub fn as_str(&self) -> &'static str {
        match self {
            HookType::Before => "before",
            HookType::After => "after",
            HookType::Error => "error",
            HookType::Cleanup => "cleanup",
        }
    }

    /// Parse from the lowercase string value (mirrors java's value-based lookup).
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "before" => Some(HookType::Before),
            "after" => Some(HookType::After),
            "error" => Some(HookType::Error),
            "cleanup" => Some(HookType::Cleanup),
            _ => None,
        }
    }
}

/// Actions that callbacks can return to control chain execution.
///
/// Mirrors java `ChainAction` (CONTINUE/BREAK/RETRY/ROLLBACK).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChainAction {
    Continue,
    Break,
    Retry,
    Rollback,
}

impl ChainAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChainAction::Continue => "continue",
            ChainAction::Break => "break",
            ChainAction::Retry => "retry",
            ChainAction::Rollback => "rollback",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "continue" => Some(ChainAction::Continue),
            "break" => Some(ChainAction::Break),
            "retry" => Some(ChainAction::Retry),
            "rollback" => Some(ChainAction::Rollback),
            _ => None,
        }
    }
}

/// Actions that filters can return to control callback execution.
///
/// Mirrors java `FilterAction` (CONTINUE/STOP/SKIP/MODIFY).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterAction {
    Continue,
    Stop,
    Skip,
    Modify,
}

impl FilterAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            FilterAction::Continue => "continue",
            FilterAction::Stop => "stop",
            FilterAction::Skip => "skip",
            FilterAction::Modify => "modify",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "continue" => Some(FilterAction::Continue),
            "stop" => Some(FilterAction::Stop),
            "skip" => Some(FilterAction::Skip),
            "modify" => Some(FilterAction::Modify),
            _ => None,
        }
    }
}

// =========================================================================
// CallbackInfo
// =========================================================================

/// Metadata and configuration for a registered callback.
///
/// Mirrors java `CallbackInfo` (lombok `@Data @Builder`). The `callback` field
/// is `Option<Callback>` so that state-snapshot tests can construct an info
/// without supplying a real closure (mirrors how the java side serializes
/// metadata only — functions are not serializable).
#[derive(Clone)]
pub struct CallbackInfo {
    /// The callback function (None in state-snapshot tests).
    pub callback: Option<Callback>,
    /// Execution priority (higher executes first).
    pub priority: i32,
    /// Whether callback should execute only once.
    pub once: bool,
    /// Whether callback is currently enabled.
    pub enabled: bool,
    /// Namespace for grouping callbacks.
    pub namespace: String,
    /// Tags for filtering.
    pub tags: HashSet<String>,
    /// Maximum retry attempts on failure.
    pub max_retries: i32,
    /// Delay between retries in seconds.
    pub retry_delay: f64,
    /// Execution timeout in seconds.
    pub timeout: Option<f64>,
    /// Timestamp when callback was registered (epoch seconds).
    pub created_at: f64,
    /// Name of the callback for logging purposes.
    pub callback_name: Option<String>,
    /// Semantic type marker, e.g. "transform". Empty string = normal callback.
    pub callback_type: String,
}

impl CallbackInfo {
    /// Builder entry point (mirrors java `CallbackInfo.builder()`).
    pub fn builder() -> CallbackInfoBuilder {
        CallbackInfoBuilder::default()
    }

    /// Display name for logging/metrics: explicit name, else "unknown" (java
    /// would use `callback.getClass().getSimpleName()`; rust closures have no
    /// type name, so "unknown" matches the java null-callback branch).
    pub fn callback_display_name(&self) -> String {
        if let Some(n) = &self.callback_name {
            if !n.is_empty() {
                return n.clone();
            }
        }
        if self.callback.is_some() {
            "anonymous".to_string()
        } else {
            "unknown".to_string()
        }
    }

    /// Identity key used for filter/rollback/error-handler lookup and metrics.
    /// Java uses reference identity (`==`) on the `Function`; rust closures
    /// have no stable address, so we key on display-name + created_at + ptr
    /// surrogate (created_at is unique enough per registration).
    pub(crate) fn id_key(&self) -> String {
        format!("{}@{}", self.callback_display_name(), self.created_at)
    }
}

/// Builder for [`CallbackInfo`] (mirrors lombok `@Builder`).
#[derive(Default)]
pub struct CallbackInfoBuilder {
    callback: Option<Callback>,
    priority: i32,
    once: bool,
    enabled: Option<bool>,
    namespace: Option<String>,
    tags: Option<HashSet<String>>,
    max_retries: i32,
    retry_delay: f64,
    timeout: Option<f64>,
    created_at: Option<f64>,
    callback_name: Option<String>,
    callback_type: Option<String>,
}

impl CallbackInfoBuilder {
    pub fn callback(mut self, cb: Callback) -> Self {
        self.callback = Some(cb);
        self
    }
    pub fn priority(mut self, v: i32) -> Self {
        self.priority = v;
        self
    }
    pub fn once(mut self, v: bool) -> Self {
        self.once = v;
        self
    }
    pub fn enabled(mut self, v: bool) -> Self {
        self.enabled = Some(v);
        self
    }
    pub fn namespace(mut self, v: impl Into<String>) -> Self {
        self.namespace = Some(v.into());
        self
    }
    pub fn tags(mut self, v: HashSet<String>) -> Self {
        self.tags = Some(v);
        self
    }
    pub fn max_retries(mut self, v: i32) -> Self {
        self.max_retries = v;
        self
    }
    pub fn retry_delay(mut self, v: f64) -> Self {
        self.retry_delay = v;
        self
    }
    pub fn timeout(mut self, v: Option<f64>) -> Self {
        self.timeout = v;
        self
    }
    pub fn created_at(mut self, v: f64) -> Self {
        self.created_at = Some(v);
        self
    }
    pub fn callback_name(mut self, v: impl Into<String>) -> Self {
        self.callback_name = Some(v.into());
        self
    }
    pub fn callback_type(mut self, v: impl Into<String>) -> Self {
        self.callback_type = Some(v.into());
        self
    }

    /// Build the [`CallbackInfo`] applying java-side defaults.
    pub fn build(self) -> CallbackInfo {
        let created_at = self.created_at.unwrap_or_else(epoch_seconds);
        CallbackInfo {
            callback: self.callback,
            priority: self.priority,
            once: self.once,
            // java default: enabled = true (the builder's @Builder.Default).
            enabled: self.enabled.unwrap_or(true),
            namespace: self.namespace.unwrap_or_else(|| "default".to_string()),
            tags: self.tags.unwrap_or_default(),
            max_retries: self.max_retries,
            retry_delay: self.retry_delay,
            timeout: self.timeout,
            created_at,
            callback_name: self.callback_name,
            callback_type: self.callback_type.unwrap_or_default(),
        }
    }
}

/// Wall-clock epoch seconds (mirrors `System.currentTimeMillis() / 1000.0`).
pub fn epoch_seconds() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

// =========================================================================
// CallbackMetrics
// =========================================================================

/// Performance metrics for callback execution. Mirrors java
/// `CallbackMetrics` (synchronized `update`). The `Mutex` mirrors java
/// `synchronized`; interior-mutable so callers hold `&self`.
#[derive(Debug)]
pub struct CallbackMetrics {
    inner: Mutex<CallbackMetricsInner>,
}

#[derive(Debug, Clone, Default)]
struct CallbackMetricsInner {
    call_count: i64,
    total_time: f64,
    min_time: f64,
    max_time: f64,
    error_count: i64,
    last_call_time: Option<f64>,
}

impl Default for CallbackMetrics {
    fn default() -> Self {
        Self {
            inner: Mutex::new(CallbackMetricsInner {
                min_time: f64::MAX,
                ..Default::default()
            }),
        }
    }
}

impl CallbackMetrics {
    /// Builder entry (mirrors java `CallbackMetrics.builder()`).
    pub fn builder() -> CallbackMetricsBuilder {
        CallbackMetricsBuilder::default()
    }

    /// Update metrics with new execution data (mirrors java `synchronized update`).
    pub fn update(&self, execution_time: f64, is_error: bool) {
        let mut g = self.inner.lock().expect("metrics lock poisoned");
        g.call_count += 1;
        g.total_time += execution_time;
        if execution_time < g.min_time {
            g.min_time = execution_time;
        }
        if execution_time > g.max_time {
            g.max_time = execution_time;
        }
        g.last_call_time = Some(epoch_seconds());
        if is_error {
            g.error_count += 1;
        }
    }

    /// Average execution time in seconds (0 if no calls).
    pub fn avg_time(&self) -> f64 {
        let g = self.inner.lock().expect("metrics lock poisoned");
        if g.call_count > 0 {
            g.total_time / g.call_count as f64
        } else {
            0.0
        }
    }

    pub fn call_count(&self) -> i64 {
        self.inner.lock().expect("lock").call_count
    }
    pub fn max_time(&self) -> f64 {
        self.inner.lock().expect("lock").max_time
    }
    pub fn error_count(&self) -> i64 {
        self.inner.lock().expect("lock").error_count
    }

    /// Convert metrics to dictionary format (mirrors java `toMap`).
    pub fn to_map(&self) -> HashMap<String, Value> {
        let g = self.inner.lock().expect("metrics lock poisoned");
        let avg = if g.call_count > 0 {
            g.total_time / g.call_count as f64
        } else {
            0.0
        };
        let mut result = HashMap::new();
        result.insert("call_count".into(), Value::from(g.call_count));
        result.insert("avg_time".into(), Value::from(avg));
        result.insert(
            "min_time".into(),
            Value::from(if g.min_time != f64::MAX {
                g.min_time
            } else {
                0.0
            }),
        );
        result.insert("max_time".into(), Value::from(g.max_time));
        result.insert("error_count".into(), Value::from(g.error_count));
        let rate = if g.call_count > 0 {
            g.error_count as f64 / g.call_count as f64
        } else {
            0.0
        };
        result.insert("error_rate".into(), Value::from(rate));
        if let Some(t) = g.last_call_time {
            result.insert("last_call_time".into(), Value::from(t));
        }
        result
    }
}

/// Builder for [`CallbackMetrics`].
#[derive(Default)]
pub struct CallbackMetricsBuilder {
    call_count: i64,
    total_time: f64,
    min_time: f64,
    max_time: f64,
    error_count: i64,
    last_call_time: Option<f64>,
}

impl CallbackMetricsBuilder {
    pub fn build(self) -> CallbackMetrics {
        CallbackMetrics {
            inner: Mutex::new(CallbackMetricsInner {
                call_count: self.call_count,
                total_time: self.total_time,
                min_time: if self.min_time == 0.0 {
                    f64::MAX
                } else {
                    self.min_time
                },
                max_time: self.max_time,
                error_count: self.error_count,
                last_call_time: self.last_call_time,
            }),
        }
    }
}

// =========================================================================
// FilterResult
// =========================================================================

/// Result returned by event filters. Mirrors java `FilterResult` (`@Builder`).
#[derive(Clone, Debug)]
pub struct FilterResult {
    /// The action to take (CONTINUE, STOP, SKIP, MODIFY).
    pub action: FilterAction,
    /// New positional arguments if action is MODIFY/CONTINUE-with-args.
    pub modified_args: Option<Vec<Value>>,
    /// New keyword arguments if action is MODIFY/CONTINUE-with-args.
    pub modified_kwargs: Option<HashMap<String, Value>>,
    /// Optional reason for the action taken.
    pub reason: Option<String>,
}

impl FilterResult {
    pub fn builder() -> FilterResultBuilder {
        FilterResultBuilder::default()
    }

    /// Create a CONTINUE result (mirrors `FilterResult.continueResult()`).
    pub fn continue_result() -> Self {
        Self {
            action: FilterAction::Continue,
            modified_args: None,
            modified_kwargs: None,
            reason: None,
        }
    }

    /// Create a CONTINUE result with modified arguments.
    pub fn continue_result_with(args: Vec<Value>, kwargs: HashMap<String, Value>) -> Self {
        Self {
            action: FilterAction::Continue,
            modified_args: Some(args),
            modified_kwargs: Some(kwargs),
            reason: None,
        }
    }

    /// Create a SKIP result with reason.
    pub fn skip_result(reason: impl Into<String>) -> Self {
        Self {
            action: FilterAction::Skip,
            modified_args: None,
            modified_kwargs: None,
            reason: Some(reason.into()),
        }
    }

    /// Create a STOP result with reason.
    pub fn stop_result(reason: impl Into<String>) -> Self {
        Self {
            action: FilterAction::Stop,
            modified_args: None,
            modified_kwargs: None,
            reason: Some(reason.into()),
        }
    }

    /// Create a MODIFY result with new arguments.
    pub fn modify_result(
        modified_args: Vec<Value>,
        modified_kwargs: HashMap<String, Value>,
    ) -> Self {
        Self {
            action: FilterAction::Modify,
            modified_args: Some(modified_args),
            modified_kwargs: Some(modified_kwargs),
            reason: None,
        }
    }
}

/// Builder for [`FilterResult`].
#[derive(Default)]
pub struct FilterResultBuilder {
    action: Option<FilterAction>,
    modified_args: Option<Vec<Value>>,
    modified_kwargs: Option<HashMap<String, Value>>,
    reason: Option<String>,
}

impl FilterResultBuilder {
    pub fn action(mut self, a: FilterAction) -> Self {
        self.action = Some(a);
        self
    }
    pub fn modified_args(mut self, a: Vec<Value>) -> Self {
        self.modified_args = Some(a);
        self
    }
    pub fn modified_kwargs(mut self, k: HashMap<String, Value>) -> Self {
        self.modified_kwargs = Some(k);
        self
    }
    pub fn reason(mut self, r: impl Into<String>) -> Self {
        self.reason = Some(r.into());
        self
    }
    pub fn build(self) -> FilterResult {
        FilterResult {
            action: self.action.unwrap_or(FilterAction::Continue),
            modified_args: self.modified_args,
            modified_kwargs: self.modified_kwargs,
            reason: self.reason,
        }
    }
}

// =========================================================================
// ChainResult / ChainContext / ExceptionContext
// =========================================================================

/// Execution context for callback chains. Mirrors java `ChainContext`.
///
/// `results`/`metadata`/`initial_kwargs` are mutated during execution; the
/// struct carries its own `Mutex`-free interior mutability via `&mut self`
/// (chain execution holds a unique mut ref). `start_time` is `Instant` (rust
/// equivalent of `System.currentTimeMillis()` for elapsed-time math).
pub struct ChainContext {
    pub event: String,
    pub initial_args: Vec<Value>,
    pub initial_kwargs: HashMap<String, Value>,
    pub results: Vec<Value>,
    pub metadata: HashMap<String, Value>,
    pub current_index: usize,
    pub completed: bool,
    pub rolled_back: bool,
    pub start_time: Instant,
}

impl ChainContext {
    /// Create a new context (mirrors java constructor). `initial_kwargs` is
    /// copied so the context owns its own mutable map (java does the same).
    pub fn new(
        event: impl Into<String>,
        initial_args: Vec<Value>,
        initial_kwargs: HashMap<String, Value>,
    ) -> Self {
        Self {
            event: event.into(),
            initial_args,
            initial_kwargs,
            results: Vec::new(),
            metadata: HashMap::new(),
            current_index: 0,
            completed: false,
            rolled_back: false,
            start_time: Instant::now(),
        }
    }

    /// Last result in the chain, or `None` (mirrors `getLastResult`).
    pub fn last_result(&self) -> Option<&Value> {
        self.results.last()
    }

    /// Copy of all results (mirrors `getAllResults`).
    pub fn all_results(&self) -> Vec<Value> {
        self.results.clone()
    }

    /// Store metadata (mirrors `setMetadata`).
    pub fn set_metadata(&mut self, key: impl Into<String>, value: Value) {
        self.metadata.insert(key.into(), value);
    }

    /// Retrieve metadata with default (mirrors `getMetadata(key, default)`).
    pub fn get_metadata(&self, key: &str, default: Value) -> Value {
        self.metadata.get(key).cloned().unwrap_or(default)
    }

    /// Elapsed time since chain start in seconds (mirrors `getElapsedTime`).
    pub fn elapsed_time(&self) -> f64 {
        self.start_time.elapsed().as_secs_f64()
    }
}

/// Result of callback chain execution. Mirrors java `ChainResult`.
///
/// `context` is boxed to break the cyclic `ChainResult` ↔ `ChainContext`
/// size dependency (ChainResult holds ChainContext by value in java; in rust
/// a struct cannot contain itself, so we box — the context outlives the result
/// because the chain drives both).
pub struct ChainResult {
    pub action: ChainAction,
    pub result: Option<Value>,
    pub context: Option<Box<ChainContext>>,
    pub error: Option<ChainError>,
}

/// Error captured during chain execution. `BaseError` is not `Clone` and
/// captures structured context; for the chain path we keep the message +
/// status so callers can surface it. Mirrors java `Exception`.
#[derive(Debug, Clone)]
pub struct ChainError {
    pub message: String,
    pub status_code: i32,
    pub is_timeout: bool,
}

impl ChainError {
    pub fn from_base(e: &BaseError) -> Self {
        Self {
            message: e.message().to_string(),
            status_code: e.status().code(),
            is_timeout: false,
        }
    }
    pub fn timeout(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            status_code: 0,
            is_timeout: true,
        }
    }
    pub fn generic(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            status_code: 0,
            is_timeout: false,
        }
    }
}

impl ChainResult {
    pub fn builder() -> ChainResultBuilder {
        ChainResultBuilder::default()
    }
}

/// Builder for [`ChainResult`].
#[derive(Default)]
pub struct ChainResultBuilder {
    action: Option<ChainAction>,
    result: Option<Value>,
    context: Option<Box<ChainContext>>,
    error: Option<ChainError>,
}

impl ChainResultBuilder {
    pub fn action(mut self, a: ChainAction) -> Self {
        self.action = Some(a);
        self
    }
    pub fn result(mut self, v: Value) -> Self {
        self.result = Some(v);
        self
    }
    pub fn context(mut self, c: ChainContext) -> Self {
        self.context = Some(Box::new(c));
        self
    }
    pub fn error(mut self, e: ChainError) -> Self {
        self.error = Some(e);
        self
    }
    pub fn build(self) -> ChainResult {
        ChainResult {
            action: self.action.unwrap_or(ChainAction::Continue),
            result: self.result,
            context: self.context,
            error: self.error,
        }
    }
}

/// Context isPassed to error handlers: the captured error + chain context.
/// Mirrors java `CallbackChain.ExceptionContext` record. Carries references
/// so the error handler can read but not move the context.
pub struct ExceptionContext<'a> {
    pub error: &'a ChainError,
    pub chain_context: &'a ChainContext,
}

// A parking_lot-or-std shim: prefer parking_lot when available (no poisoning,
// faster), fall back to std. Currently the crate uses std::sync::Mutex
// everywhere; we expose a thin alias so future migration is localized.
#[allow(dead_code)]
mod parking_or_std {
    pub use std::sync::Mutex;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_type_roundtrip() {
        assert_eq!(HookType::Before.as_str(), "before");
        assert_eq!(HookType::After.as_str(), "after");
        assert_eq!(HookType::Error.as_str(), "error");
        assert_eq!(HookType::Cleanup.as_str(), "cleanup");
        assert_eq!(HookType::from_str("BEFORE"), Some(HookType::Before));
        assert_eq!(HookType::from_str("nope"), None);
    }

    #[test]
    fn chain_action_roundtrip() {
        assert_eq!(ChainAction::Break.as_str(), "break");
        assert_eq!(
            ChainAction::from_str("ROLLBACK"),
            Some(ChainAction::Rollback)
        );
    }

    #[test]
    fn filter_action_roundtrip() {
        assert_eq!(FilterAction::Modify.as_str(), "modify");
        assert_eq!(FilterAction::from_str("skip"), Some(FilterAction::Skip));
    }

    #[test]
    fn callback_info_builder_defaults() {
        let info = CallbackInfo::builder().callback_name("my-cb").build();
        assert_eq!(info.namespace, "default");
        assert!(info.enabled);
        assert_eq!(info.priority, 0);
        assert!(!info.once);
        assert!(info.tags.is_empty());
        assert_eq!(info.callback_type, "");
        assert_eq!(info.callback_display_name(), "my-cb");
    }

    #[test]
    fn callback_info_display_name_anonymous_when_no_name() {
        let cb: Callback = Arc::new(|_| Value::Null);
        let info = CallbackInfo::builder().callback(cb).build();
        assert_eq!(info.callback_display_name(), "anonymous");
    }

    #[test]
    fn callback_info_display_name_unknown_when_no_callback() {
        let info = CallbackInfo::builder().build();
        assert_eq!(info.callback_display_name(), "unknown");
    }

    #[test]
    fn callback_metrics_update_and_avg() {
        let m = CallbackMetrics::default();
        m.update(0.5, false);
        m.update(1.5, false);
        m.update(0.0, true);
        assert_eq!(m.call_count(), 3);
        assert_eq!(m.error_count(), 1);
        assert!((m.avg_time() - (0.5 + 1.5 + 0.0) / 3.0).abs() < 1e-9);
        let map = m.to_map();
        assert_eq!(map.get("call_count").and_then(|v| v.as_i64()), Some(3));
        assert_eq!(map.get("error_count").and_then(|v| v.as_i64()), Some(1));
        assert!(map.contains_key("error_rate"));
        assert!(map.contains_key("last_call_time"));
    }

    #[test]
    fn filter_result_constructors() {
        assert_eq!(
            FilterResult::continue_result().action,
            FilterAction::Continue
        );
        let s = FilterResult::skip_result("nope");
        assert_eq!(s.action, FilterAction::Skip);
        assert_eq!(s.reason.as_deref(), Some("nope"));
        assert_eq!(FilterResult::stop_result("halt").action, FilterAction::Stop);
        let m = FilterResult::modify_result(vec![], HashMap::new());
        assert_eq!(m.action, FilterAction::Modify);
    }

    #[test]
    fn chain_context_metadata_and_results() {
        let mut ctx = ChainContext::new("e", vec![], HashMap::new());
        ctx.results.push(Value::from(1));
        ctx.results.push(Value::from(2));
        assert_eq!(ctx.last_result().and_then(|v| v.as_i64()), Some(2));
        assert_eq!(ctx.all_results().len(), 2);
        ctx.set_metadata("k", Value::from("v"));
        assert_eq!(ctx.get_metadata("k", Value::Null), Value::from("v"));
        assert_eq!(
            ctx.get_metadata("missing", Value::from(42)),
            Value::from(42)
        );
        assert!(ctx.elapsed_time() >= 0.0);
    }
}
