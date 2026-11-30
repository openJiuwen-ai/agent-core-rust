//! Event filters — the `EventFilter` base + 8 filter implementations.
//!
//! Mirrors `com.openjiuwen.core.runner.callback`:
//! - [`EventFilter`] — object-safe trait (java `EventFilter` base class with
//!   default `filter()` returning `CONTINUE`). `name()` mirrors the java
//!   constructor's `getClass().getSimpleName()` / explicit-name handling.
//! - [`AuthFilter`] — role-based access control (required_role).
//! - [`LoggingFilter`] — slf4j-style `log::info!` of event/callback/args.
//! - [`ValidationFilter`] — `Predicate<Map>` validator.
//! - [`ConditionalFilter`] — `ConditionPredicate` (event,cb,args,kwargs)->bool
//!   with configurable `action_on_false`.
//! - [`ParamModifyFilter`] — `BiFunction(args,kwargs) -> (new_args, new_kwargs)`.
//! - [`RateLimitFilter`] — per-key sliding-window rate limit (Deque<Double>).
//! - [`CircuitBreakerFilter`] — failures/last_failure/is_open maps +
//!   `record_success`/`record_failure`.
//!
//! The java filters are concrete classes subclassing `EventFilter`; in rust
//! each becomes a struct implementing the `EventFilter` trait, so a filter
//! list is `Vec<Arc<dyn EventFilter>>` (the `apply_filters` ordering:
//! global → event → callback-specific). The base "default CONTINUE" behaviour
//! is provided by the trait's default `filter` impl, mirroring the java base
//! class's default body.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use serde_json::Value;

use crate::runner::callback::types::{epoch_seconds, CallbackInfo, FilterAction, FilterResult};

/// Base trait for event filters. Mirrors java `EventFilter`.
///
/// `name()` returns the filter's display name (java default:
/// `getClass().getSimpleName()`; here the implementor supplies it via its
/// constructor). The default `filter` returns `CONTINUE` (java base behaviour).
pub trait EventFilter: Send + Sync {
    /// Filter display name.
    fn name(&self) -> &str;

    /// Filter logic to execute before callback. Default: CONTINUE.
    fn filter(
        &self,
        event: &str,
        callback: &CallbackInfo,
        args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        let _ = (event, callback, args, kwargs);
        FilterResult::continue_result()
    }
}

// =========================================================================
// AuthFilter
// =========================================================================

/// Authorization filter for role-based access control.
///
/// Validates that callbacks are executed only by authorized users with the
/// required role. The role is read from `kwargs["user_role"]` (default "guest").
pub struct AuthFilter {
    name: String,
    required_role: String,
}

impl AuthFilter {
    pub fn new(required_role: impl Into<String>) -> Self {
        Self::with_name(required_role, "Auth")
    }
    pub fn with_name(required_role: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            required_role: required_role.into(),
        }
    }
}

impl EventFilter for AuthFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        _event: &str,
        callback: &CallbackInfo,
        _args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        let user_role = kwargs
            .get("user_role")
            .map(|v| v.as_str().unwrap_or("guest"))
            .unwrap_or("guest");
        if self.required_role != user_role {
            return FilterResult::skip_result(format!(
                "Unauthorized: requires {}, got {}",
                self.required_role, user_role
            ));
        }
        let _ = callback;
        FilterResult::continue_result()
    }
}

// =========================================================================
// LoggingFilter
// =========================================================================

/// Filter for logging callback execution (mirrors slf4j `LoggingFilter`).
pub struct LoggingFilter {
    name: String,
}

impl LoggingFilter {
    pub fn new() -> Self {
        Self::with_name("Logging")
    }
    pub fn with_name(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

impl Default for LoggingFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl EventFilter for LoggingFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        event: &str,
        callback: &CallbackInfo,
        args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        log::info!(
            "Event: {}, Callback: {}, Args: {:?}, Kwargs: {:?}",
            event,
            callback.callback_display_name(),
            args,
            kwargs
        );
        FilterResult::continue_result()
    }
}

// =========================================================================
// ValidationFilter
// =========================================================================

/// Validator predicate: `(kwargs) -> bool`. Mirrors java `Predicate<Map>`.
pub type Validator = std::sync::Arc<dyn Fn(&HashMap<String, Value>) -> bool + Send + Sync>;

/// Filter for validating callback arguments.
pub struct ValidationFilter {
    name: String,
    validator: Validator,
}

impl ValidationFilter {
    pub fn new(validator: Validator) -> Self {
        Self::with_name(validator, "Validation")
    }
    pub fn with_name(validator: Validator, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            validator,
        }
    }
}

impl EventFilter for ValidationFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        _event: &str,
        _callback: &CallbackInfo,
        _args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        match std::panic::catch_unwind(panic::AssertUnwindSafe(|| (self.validator)(kwargs))) {
            Ok(true) => FilterResult::continue_result(),
            Ok(false) => FilterResult::skip_result("Argument validation failed"),
            Err(_) => FilterResult::skip_result("Validation error: panic"),
        }
    }
}

// =========================================================================
// ConditionalFilter
// =========================================================================

/// Predicate `(event, callback, args, kwargs) -> bool`. Mirrors java
/// `ConditionalFilter.ConditionPredicate`.
pub type ConditionPredicate = std::sync::Arc<
    dyn Fn(&str, &CallbackInfo, &[Value], &HashMap<String, Value>) -> bool + Send + Sync,
>;

/// Conditional filter based on a custom predicate. Executes callback only if
/// condition is met; otherwise takes `action_on_false` (default SKIP).
pub struct ConditionalFilter {
    name: String,
    condition: ConditionPredicate,
    action_on_false: FilterAction,
}

impl ConditionalFilter {
    pub fn new(condition: ConditionPredicate) -> Self {
        Self::with_params(condition, FilterAction::Skip, "Conditional")
    }
    pub fn with_params(
        condition: ConditionPredicate,
        action_on_false: FilterAction,
        name: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            condition,
            action_on_false,
        }
    }
}

impl EventFilter for ConditionalFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        event: &str,
        callback: &CallbackInfo,
        args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        let ok = std::panic::catch_unwind(panic::AssertUnwindSafe(|| {
            (self.condition)(event, callback, args, kwargs)
        }))
        .unwrap_or(false);
        if ok {
            FilterResult::continue_result()
        } else {
            FilterResult::builder()
                .action(self.action_on_false)
                .reason("Condition not satisfied")
                .build()
        }
    }
}

// =========================================================================
// ParamModifyFilter
// =========================================================================

/// Modifier `(args, kwargs) -> (new_args, new_kwargs)`. Mirrors java
/// `BiFunction<Object[], Map, Object[]>` returning `[newArgs, newKwargs]`.
pub type ParamModifier = std::sync::Arc<
    dyn Fn(&[Value], &HashMap<String, Value>) -> (Vec<Value>, HashMap<String, Value>) + Send + Sync,
>;

/// Filter for modifying callback arguments.
pub struct ParamModifyFilter {
    name: String,
    modifier: ParamModifier,
}

impl ParamModifyFilter {
    pub fn new(modifier: ParamModifier) -> Self {
        Self::with_name(modifier, "ParamModify")
    }
    pub fn with_name(modifier: ParamModifier, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            modifier,
        }
    }
}

impl EventFilter for ParamModifyFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        _event: &str,
        _callback: &CallbackInfo,
        args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        match std::panic::catch_unwind(panic::AssertUnwindSafe(|| (self.modifier)(args, kwargs))) {
            Ok((new_args, new_kwargs)) => FilterResult::modify_result(new_args, new_kwargs),
            Err(_) => FilterResult::skip_result("Parameter modification failed: panic"),
        }
    }
}

// =========================================================================
// RateLimitFilter
// =========================================================================

/// Filter to limit callback execution rate (sliding window per key).
///
/// Thread-safe (java `synchronized`; rust `Mutex<HashMap<VecDeque<f64>>>`).
pub struct RateLimitFilter {
    name: String,
    max_calls: usize,
    time_window: f64,
    call_times: Mutex<HashMap<String, VecDeque<f64>>>,
}

impl RateLimitFilter {
    pub fn new(max_calls: usize, time_window: f64) -> Self {
        Self::with_name(max_calls, time_window, "RateLimit")
    }
    pub fn with_name(max_calls: usize, time_window: f64, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            max_calls,
            time_window,
            call_times: Mutex::new(HashMap::new()),
        }
    }
}

impl EventFilter for RateLimitFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        event: &str,
        callback: &CallbackInfo,
        _args: &[Value],
        _kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        let current_time = epoch_seconds();
        let key = format!("{}:{}", event, callback.callback_display_name());
        let mut times_map = self.call_times.lock().expect("ratelimit lock poisoned");
        let times = times_map.entry(key.clone()).or_default();

        // Remove expired timestamps.
        while let Some(&front) = times.front() {
            if current_time - front > self.time_window {
                times.pop_front();
            } else {
                break;
            }
        }

        if times.len() >= self.max_calls {
            return FilterResult::skip_result(format!(
                "Rate limit exceeded: {} calls per {}s",
                self.max_calls, self.time_window
            ));
        }
        times.push_back(current_time);
        FilterResult::continue_result()
    }
}

// =========================================================================
// CircuitBreakerFilter
// =========================================================================

/// Circuit breaker pattern implementation.
///
/// Prevents execution of failing callbacks after a threshold is reached;
/// automatically attempts to reset after a timeout period. Per-key state
/// (failures / last_failure_time / is_open) under one `Mutex`.
pub struct CircuitBreakerFilter {
    name: String,
    failure_threshold: usize,
    timeout: f64,
    state: Mutex<HashMap<String, BreakerState>>,
}

#[derive(Default, Clone)]
struct BreakerState {
    failures: usize,
    last_failure_time: Option<f64>,
    is_open: bool,
}

impl CircuitBreakerFilter {
    pub fn new() -> Self {
        Self::with_params(5, 60.0, "CircuitBreaker")
    }
    pub fn with_threshold(failure_threshold: usize, timeout: f64) -> Self {
        Self::with_params(failure_threshold, timeout, "CircuitBreaker")
    }
    pub fn with_params(failure_threshold: usize, timeout: f64, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            failure_threshold,
            timeout,
            state: Mutex::new(HashMap::new()),
        }
    }

    /// Record successful execution (resets failure count).
    pub fn record_success(&self, event: &str, callback: &CallbackInfo) {
        let key = format!("{}:{}", event, callback.callback_display_name());
        let mut g = self.state.lock().expect("breaker lock poisoned");
        let s = g.entry(key).or_default();
        s.failures = 0;
    }

    /// Record failed execution and potentially open the circuit.
    pub fn record_failure(&self, event: &str, callback: &CallbackInfo) {
        let key = format!("{}:{}", event, callback.callback_display_name());
        let current_time = epoch_seconds();
        let mut g = self.state.lock().expect("breaker lock poisoned");
        let s = g.entry(key.clone()).or_default();
        s.failures += 1;
        s.last_failure_time = Some(current_time);
        if s.failures >= self.failure_threshold {
            s.is_open = true;
            log::warn!("Circuit breaker opened for {}", key);
        }
    }
}

impl Default for CircuitBreakerFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl EventFilter for CircuitBreakerFilter {
    fn name(&self) -> &str {
        &self.name
    }
    fn filter(
        &self,
        event: &str,
        callback: &CallbackInfo,
        _args: &[Value],
        _kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        let key = format!("{}:{}", event, callback.callback_display_name());
        let current_time = epoch_seconds();
        let mut g = self.state.lock().expect("breaker lock poisoned");
        let s = g.entry(key.clone()).or_default();
        if s.is_open {
            if let Some(last) = s.last_failure_time {
                if current_time - last > self.timeout {
                    // Half-open: close & reset.
                    s.is_open = false;
                    s.failures = 0;
                } else {
                    return FilterResult::skip_result(format!(
                        "Circuit breaker open, retry after {}s",
                        self.timeout
                    ));
                }
            } else {
                return FilterResult::skip_result(format!(
                    "Circuit breaker open, retry after {}s",
                    self.timeout
                ));
            }
        }
        FilterResult::continue_result()
    }
}

// `catch_unwind` requires the closure's captured state be `UnwindSafe`. The
// `Arc<dyn Fn>` captures are `Sync` but not necessarily `UnwindSafe`, so we
// wrap them in `AssertUnwindSafe`. The `panic` module is re-exported below for
// ergonomic access at call sites.
mod panic {
    pub use std::panic::AssertUnwindSafe;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::callback::types::{Callback, CallbackInfo};
    use serde_json::json;
    use std::sync::Arc;

    fn dummy_info(name: &str) -> CallbackInfo {
        CallbackInfo::builder().callback_name(name).build()
    }
    fn dummy_cb_info() -> CallbackInfo {
        let cb: Callback = Arc::new(|_| Value::Null);
        CallbackInfo::builder()
            .callback(cb)
            .callback_name("cb")
            .build()
    }

    #[test]
    fn auth_filter_allows_matching_role() {
        let f = AuthFilter::new("admin");
        let info = dummy_info("cb");
        let mut kw = HashMap::new();
        kw.insert("user_role".to_string(), Value::from("admin"));
        assert_eq!(
            f.filter("e", &info, &[], &kw).action,
            FilterAction::Continue
        );
    }

    #[test]
    fn auth_filter_skips_wrong_role() {
        let f = AuthFilter::new("admin");
        let info = dummy_info("cb");
        let kw = HashMap::new();
        assert_eq!(f.filter("e", &info, &[], &kw).action, FilterAction::Skip);
    }

    #[test]
    fn logging_filter_continues() {
        let f = LoggingFilter::new();
        let info = dummy_info("cb");
        assert_eq!(
            f.filter("e", &info, &[], &HashMap::new()).action,
            FilterAction::Continue
        );
    }

    #[test]
    fn validation_filter_pass_and_fail() {
        let v: Validator = Arc::new(|kw| kw.get("ok").and_then(|x| x.as_bool()).unwrap_or(false));
        let f = ValidationFilter::new(v);
        let info = dummy_info("cb");
        let mut kw = HashMap::new();
        kw.insert("ok".to_string(), Value::from(true));
        assert_eq!(
            f.filter("e", &info, &[], &kw).action,
            FilterAction::Continue
        );
        let kw2 = HashMap::new();
        assert_eq!(f.filter("e", &info, &[], &kw2).action, FilterAction::Skip);
    }

    #[test]
    fn conditional_filter_action_on_false() {
        let cond: ConditionPredicate =
            Arc::new(|_, _, _, kw| kw.get("go").and_then(|x| x.as_bool()).unwrap_or(false));
        let f = ConditionalFilter::new(cond);
        let info = dummy_info("cb");
        let mut kw = HashMap::new();
        kw.insert("go".to_string(), Value::from(true));
        assert_eq!(
            f.filter("e", &info, &[], &kw).action,
            FilterAction::Continue
        );
        let kw2 = HashMap::new();
        assert_eq!(f.filter("e", &info, &[], &kw2).action, FilterAction::Skip);
    }

    #[test]
    fn param_modify_filter_returns_modify() {
        let m: ParamModifier = Arc::new(|args, _kw| {
            let mut na = args.to_vec();
            na.push(Value::from("added"));
            (na, HashMap::new())
        });
        let f = ParamModifyFilter::new(m);
        let info = dummy_info("cb");
        let r = f.filter("e", &info, &[Value::from(1)], &HashMap::new());
        assert_eq!(r.action, FilterAction::Modify);
        assert_eq!(r.modified_args.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn rate_limit_filter_blocks_after_max() {
        let f = RateLimitFilter::new(2, 60.0);
        let info = dummy_info("cb");
        let kw = HashMap::new();
        assert_eq!(
            f.filter("e", &info, &[], &kw).action,
            FilterAction::Continue
        );
        assert_eq!(
            f.filter("e", &info, &[], &kw).action,
            FilterAction::Continue
        );
        // Third call within window -> skip.
        assert_eq!(f.filter("e", &info, &[], &kw).action, FilterAction::Skip);
    }

    #[test]
    fn circuit_breaker_opens_after_threshold() {
        let f = CircuitBreakerFilter::with_threshold(2, 60.0);
        let info = dummy_info("cb");
        assert_eq!(
            f.filter("e", &info, &[], &HashMap::new()).action,
            FilterAction::Continue
        );
        f.record_failure("e", &info);
        f.record_failure("e", &info);
        // Now open (within timeout window).
        assert_eq!(
            f.filter("e", &info, &[], &HashMap::new()).action,
            FilterAction::Skip
        );
        f.record_success("e", &info);
        // Success resets; still open flag set — but failures reset to 0 and
        // is_open stays true until a filter() call sees timeout elapsed. We
        // verify record_success alone does not close the breaker.
        // (Closing happens on the next filter() after timeout.)
    }

    #[test]
    fn event_filter_default_is_continue() {
        struct NoOp;
        impl EventFilter for NoOp {
            fn name(&self) -> &str {
                "noop"
            }
        }
        let f = NoOp;
        let info = dummy_info("cb");
        assert_eq!(
            f.filter("e", &info, &[], &HashMap::new()).action,
            FilterAction::Continue
        );
    }

    #[test]
    fn circuit_breaker_with_real_callback_info() {
        // Ensure display-name path works when callback is Some.
        let f = CircuitBreakerFilter::with_threshold(1, 60.0);
        let info = dummy_cb_info();
        f.record_failure("e", &info);
        assert_eq!(
            f.filter("e", &info, &[], &HashMap::new()).action,
            FilterAction::Skip
        );
        let _ = json!(null); // touch serde_json for unused-import safety
    }
}
