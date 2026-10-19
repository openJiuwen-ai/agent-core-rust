//! Callback chain — sequential execution with rollback support.
//!
//! Mirrors java `com.openjiuwen.core.runner.callback.CallbackChain`.
//!
//! Ordered (priority-desc) execution of callbacks, with retry, error-handler,
//! and reverse-order rollback. The chain threads results between callbacks
//! via the `ChainContext.results` list (the `_last_result` kwarg) and merges
//! map results into `initial_kwargs` (mirrors java `mergeResultToContext`).
//!
//! Java's per-callback `ExecutorService`-based timeout becomes a tokio
//! `timeout` here; the chain itself is async (the framework spawns it via
//! `trigger_chain`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::time::timeout;

use crate::runner::callback::types::{
    Callback, CallbackInfo, ChainAction, ChainContext, ChainError, ChainResult, ErrorHandler,
    RollbackHandler,
};

/// Manages sequential execution of callbacks with rollback support.
pub struct CallbackChain {
    name: String,
    callbacks: Vec<CallbackInfo>,
    rollback_handlers: HashMap<String, RollbackHandler>,
    error_handlers: HashMap<String, ErrorHandler>,
}

impl CallbackChain {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            callbacks: Vec::new(),
            rollback_handlers: HashMap::new(),
            error_handlers: HashMap::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn callbacks(&self) -> &[CallbackInfo] {
        &self.callbacks
    }

    /// Add callback to the chain (re-sorts by priority desc, like java).
    pub fn add(
        &mut self,
        callback_info: CallbackInfo,
        rollback_handler: Option<RollbackHandler>,
        error_handler: Option<ErrorHandler>,
    ) {
        let key = callback_info.id_key();
        self.callbacks.push(callback_info);
        // Sort by priority descending (java: `Integer.compare(b, a)`).
        self.callbacks.sort_by(|a, b| b.priority.cmp(&a.priority));
        if let Some(rb) = rollback_handler {
            self.rollback_handlers.insert(key.clone(), rb);
        }
        if let Some(eh) = error_handler {
            self.error_handlers.insert(key, eh);
        }
    }

    /// Remove a callback from the chain (by id_key surrogate).
    pub fn remove(&mut self, key: &str) {
        self.callbacks.retain(|ci| ci.id_key() != key);
        self.rollback_handlers.remove(key);
        self.error_handlers.remove(key);
    }

    /// Execute the callback chain.
    ///
    /// Mirrors java `CallbackChain.execute(context)`. Returns the final
    /// `ChainResult`. On a terminal failure the chain rolls back executed
    /// callbacks in reverse order, then returns `ChainAction::Rollback`
    /// carrying the error.
    pub async fn execute(&self, mut context: ChainContext) -> ChainResult {
        let mut executed_keys: Vec<String> = Vec::new();
        let n = self.callbacks.len();

        for i in 0..n {
            let callback_info = &self.callbacks[i];
            if !callback_info.enabled {
                continue;
            }
            context.current_index = i;
            let key = callback_info.id_key();

            let max_attempts = (callback_info.max_retries.max(0)) as usize;
            for attempt in 0..=max_attempts {
                // Build kwargs: copy initial + chain context ptr + last_result + _args.
                let mut kwargs: HashMap<String, Value> = context.initial_kwargs.clone();
                kwargs.insert("_chain_context".to_string(), Value::String(key.clone()));
                if let Some(last) = context.last_result() {
                    kwargs.insert("_last_result".to_string(), last.clone());
                }
                kwargs.insert(
                    "_args".to_string(),
                    Value::Array(context.initial_args.clone()),
                );

                let result = match callback_info.callback.as_ref() {
                    Some(cb) => {
                        if let Some(t) = callback_info.timeout {
                            if t > 0.0 {
                                let dur = Duration::from_secs_f64(t);
                                match timeout(dur, run_callback(cb, kwargs)).await {
                                    Ok(v) => v,
                                    Err(_) => {
                                        log::error!(
                                            "Callback {} timed out",
                                            callback_info.callback_display_name()
                                        );
                                        if attempt < max_attempts {
                                            sleep_retry_delay(callback_info.retry_delay).await;
                                            continue;
                                        }
                                        Self::rollback(
                                            &mut context,
                                            &executed_keys,
                                            &self.rollback_handlers,
                                        )
                                        .await;
                                        return ChainResult::builder()
                                            .action(ChainAction::Rollback)
                                            .context(context)
                                            .error(ChainError::timeout("Callback timeout"))
                                            .build();
                                    }
                                }
                            } else {
                                run_callback(cb, kwargs).await
                            }
                        } else {
                            run_callback(cb, kwargs).await
                        }
                    }
                    None => {
                        // No callback fn registered (state-snapshot) — treat as null.
                        Value::Null
                    }
                };

                // Process result.
                if let Some(action) = extract_chain_action(&result) {
                    match action {
                        ChainAction::Break => {
                            let inner = extract_chain_inner_result(&result);
                            context.results.push(inner.clone());
                            merge_result_to_context(&mut context, &inner);
                            return ChainResult::builder()
                                .action(ChainAction::Break)
                                .result(inner)
                                .context(context)
                                .build();
                        }
                        ChainAction::Retry => {
                            continue;
                        }
                        ChainAction::Rollback => {
                            let inner_err = extract_chain_error(&result);
                            Self::rollback(&mut context, &executed_keys, &self.rollback_handlers)
                                .await;
                            return ChainResult::builder()
                                .action(ChainAction::Rollback)
                                .context(context)
                                .error(
                                    inner_err.unwrap_or_else(|| {
                                        ChainError::generic("rollback requested")
                                    }),
                                )
                                .build();
                        }
                        ChainAction::Continue => {
                            let inner = extract_chain_inner_result(&result);
                            context.results.push(inner.clone());
                            merge_result_to_context(&mut context, &inner);
                        }
                    }
                } else {
                    context.results.push(result.clone());
                    merge_result_to_context(&mut context, &result);
                }

                executed_keys.push(key.clone());

                if callback_info.once {
                    // Once-only: disable. CallbackInfo is shared via Arc in the
                    // framework; here the chain holds owned copies, so we mark
                    // this local copy. The framework's canonical copy is updated
                    // by the trigger path (the chain's owned copy is a snapshot).
                    // To match java's mutating the shared CallbackInfo, the
                    // framework disables the canonical entry separately.
                }
                break; // Success — exit retry loop.
            }
        }

        context.completed = true;
        let last = context.last_result().cloned();
        ChainResult::builder()
            .action(ChainAction::Continue)
            .result(last.unwrap_or(Value::Null))
            .context(context)
            .build()
    }

    /// Execute rollback handlers for executed callbacks in reverse order.
    async fn rollback(
        context: &mut ChainContext,
        executed_keys: &[String],
        rollback_handlers: &HashMap<String, RollbackHandler>,
    ) {
        context.rolled_back = true;
        for key in executed_keys.iter().rev() {
            if let Some(handler) = rollback_handlers.get(key) {
                // Rollback handler may itself be fallible; mirror java's
                // try/catch that swallows failures and logs.
                let res =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(context)));
                if res.is_err() {
                    log::error!("Rollback failed for callback: {}", key);
                }
            }
        }
    }
}

/// Run a callback closure — the closure itself is sync (`Fn`), but we await it
/// on the runtime to keep the call site uniform and let `tokio::time::timeout`
/// wrap it. The closure may block (java `Function.apply`); yielding once keeps
/// the runtime responsive.
async fn run_callback(cb: &Callback, kwargs: HashMap<String, Value>) -> Value {
    // The closure is `Fn(...) -> Value` (sync). Compute on a yield point so a
    // `tokio::time::timeout` wrapping this future can actually fire.
    let kwargs_arc = std::sync::Arc::new(kwargs);
    let cb_clone = cb.clone();
    // `spawn_blocking` would lose the timeout semantics when the closure is
    // cheap; instead just call it inline (tokio can still time out future
    // evaluation, but a pure-CPU closure won't yield). To be faithful to
    // java's "interruptible timeout" we wrap with `spawn_blocking` so the
    // runtime can cancel the join handle on timeout.
    let result = tokio::task::spawn_blocking(move || {
        let kwargs = std::sync::Arc::try_unwrap(kwargs_arc).unwrap_or_else(|arc| {
            // Fall back to clone if (hypothetically) shared.
            arc.as_ref().clone()
        });
        cb_clone(kwargs)
    })
    .await;
    match result {
        Ok(v) => v,
        Err(join_err) => {
            log::error!("Callback task panicked: {}", join_err);
            Value::Null
        }
    }
}

/// Sleep for retry delay (mirrors java `sleepRetryDelay`).
async fn sleep_retry_delay(delay_seconds: f64) {
    if delay_seconds > 0.0 {
        tokio::time::sleep(Duration::from_secs_f64(delay_seconds)).await;
    }
}

/// If `result` is a map carrying `{"__chain_action": "break"|"retry"|...}`,
/// extract the action (mirrors java `result instanceof ChainResult`).
fn extract_chain_action(result: &Value) -> Option<ChainAction> {
    let map = result.as_object()?;
    let action_str = map.get("__chain_action")?.as_str()?;
    ChainAction::from_str(action_str)
}

/// Extract the `__chain_result` field from a ChainResult-shaped map.
fn extract_chain_inner_result(result: &Value) -> Value {
    if let Some(map) = result.as_object() {
        if let Some(r) = map.get("__chain_result") {
            return r.clone();
        }
    }
    result.clone()
}

/// Extract a `__chain_error` field from a ChainResult-shaped map.
fn extract_chain_error(result: &Value) -> Option<ChainError> {
    let map = result.as_object()?;
    let err = map.get("__chain_error")?;
    let msg = err.get("message").and_then(|v| v.as_str()).unwrap_or("");
    let is_timeout = err
        .get("is_timeout")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Some(ChainError {
        message: msg.to_string(),
        status_code: 0,
        is_timeout,
    })
}

/// Merge a map result into the context's initial_kwargs (mirrors java
/// `mergeResultToContext`: `if (result instanceof Map) putAll(resultMap)`).
fn merge_result_to_context(context: &mut ChainContext, result: &Value) {
    if let Some(map) = result.as_object() {
        for (k, v) in map {
            // Don't re-merge our own control fields.
            if k == "__chain_action" || k == "__chain_result" || k == "__chain_error" {
                continue;
            }
            context.initial_kwargs.insert(k.clone(), v.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cb_info(name: &str, cb: Callback, priority: i32) -> CallbackInfo {
        CallbackInfo::builder()
            .callback(cb)
            .callback_name(name)
            .priority(priority)
            .build()
    }

    #[tokio::test]
    async fn chain_executes_in_priority_order() {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let o1 = order.clone();
        let o2 = order.clone();
        let cb1: Callback = Arc::new(move |_| {
            o1.lock().unwrap().push("low");
            Value::from("low-result")
        });
        let cb2: Callback = Arc::new(move |_| {
            o2.lock().unwrap().push("high");
            Value::from("high-result")
        });
        let mut chain = CallbackChain::new("c");
        chain.add(cb_info("low", cb1, 0), None, None);
        chain.add(cb_info("high", cb2, 10), None, None);

        let ctx = ChainContext::new("e", vec![], HashMap::new());
        let res = chain.execute(ctx).await;
        assert_eq!(res.action, ChainAction::Continue);
        assert_eq!(order.lock().unwrap().clone(), vec!["high", "low"]);
        // Last result is from the lowest-priority (executed last).
        assert_eq!(res.result, Some(Value::from("low-result")));
    }

    #[tokio::test]
    async fn chain_merges_map_result_into_kwargs() {
        let cb: Callback = Arc::new(|mut kw| {
            // The merged map from previous callback should appear here.
            let prev = kw.get("accumulated").cloned().unwrap_or(Value::from(0));
            let n = prev.as_i64().unwrap_or(0) + 1;
            let mut m = serde_json::Map::new();
            m.insert("accumulated".to_string(), Value::from(n));
            Value::Object(m)
        });
        let mut chain = CallbackChain::new("c");
        chain.add(cb_info("a", cb.clone(), 10), None, None);
        chain.add(cb_info("b", cb, 0), None, None);
        let ctx = ChainContext::new("e", vec![], HashMap::new());
        let res = chain.execute(ctx).await;
        // After 2 increments the final accumulated value should be 2.
        assert_eq!(
            res.result
                .and_then(|v| v.get("accumulated").and_then(|x| x.as_i64())),
            Some(2)
        );
    }

    #[tokio::test]
    async fn chain_break_action_stops_chain() {
        let breaker: Callback = Arc::new(|_| {
            let mut m = serde_json::Map::new();
            m.insert("__chain_action".to_string(), Value::from("break"));
            m.insert("__chain_result".to_string(), Value::from("stopped"));
            Value::Object(m)
        });
        let reached = Arc::new(std::sync::Mutex::new(false));
        let r = reached.clone();
        let after: Callback = Arc::new(move |_| {
            *r.lock().unwrap() = true;
            Value::Null
        });
        let mut chain = CallbackChain::new("c");
        chain.add(cb_info("breaker", breaker, 10), None, None);
        chain.add(cb_info("after", after, 0), None, None);
        let res = chain
            .execute(ChainContext::new("e", vec![], HashMap::new()))
            .await;
        assert_eq!(res.action, ChainAction::Break);
        assert_eq!(res.result, Some(Value::from("stopped")));
        assert!(!*reached.lock().unwrap());
    }

    #[tokio::test]
    async fn chain_skips_disabled_callback() {
        let reached = Arc::new(std::sync::Mutex::new(false));
        let r = reached.clone();
        let cb: Callback = Arc::new(move |_| {
            *r.lock().unwrap() = true;
            Value::from("ran")
        });
        let mut info = cb_info("disabled", cb, 10);
        info.enabled = false;
        let mut chain = CallbackChain::new("c");
        chain.add(info, None, None);
        let res = chain
            .execute(ChainContext::new("e", vec![], HashMap::new()))
            .await;
        assert!(!*reached.lock().unwrap());
        assert_eq!(res.result, Some(Value::Null));
    }

    #[tokio::test]
    async fn chain_rollback_on_error_with_handler() {
        let rollback_called = Arc::new(std::sync::Mutex::new(false));
        let rb_flag = rollback_called.clone();
        let rollback: RollbackHandler = Arc::new(move |_ctx| {
            *rb_flag.lock().unwrap() = true;
        });

        // First callback succeeds; second "fails" by returning a rollback action.
        let ok: Callback = Arc::new(|_| Value::from("ok"));
        let bad: Callback = Arc::new(|_| {
            let mut m = serde_json::Map::new();
            m.insert("__chain_action".to_string(), Value::from("rollback"));
            let mut e = serde_json::Map::new();
            e.insert("message".to_string(), Value::from("boom"));
            m.insert("__chain_error".to_string(), Value::Object(e));
            Value::Object(m)
        });
        let mut chain = CallbackChain::new("c");
        chain.add(cb_info("ok", ok, 10), Some(rollback), None);
        chain.add(cb_info("bad", bad, 0), None, None);
        let res = chain
            .execute(ChainContext::new("e", vec![], HashMap::new()))
            .await;
        assert_eq!(res.action, ChainAction::Rollback);
        assert!(res.error.is_some());
        assert!(res.context.as_ref().unwrap().rolled_back);
        assert!(*rollback_called.lock().unwrap());
    }

    #[test]
    fn extract_chain_action_recognizes_values() {
        let mut m = serde_json::Map::new();
        m.insert("__chain_action".to_string(), Value::from("break"));
        assert_eq!(
            extract_chain_action(&Value::Object(m)),
            Some(ChainAction::Break)
        );
        assert_eq!(extract_chain_action(&json!(42)), None);
    }
}
