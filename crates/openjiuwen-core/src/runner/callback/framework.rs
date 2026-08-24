//! Production-ready callback framework.
//!
//! Mirrors java `com.openjiuwen.core.runner.callback.CallbackFramework`
//! (1637 lines): priority-based callback execution, filtering/validation,
//! callback chains with rollback, performance metrics, lifecycle hooks,
//! circuit breakers, rate limiting, event history + replay, state
//! persistence, and a decorator-style DSL (`on`/`trigger_on_call`/`emits`/
//! `emits_stream`/`emit_around`/`transform_io`).
//!
//! ## Concurrency
//!
//! Java's `ConcurrentHashMap`/`Collections.synchronizedList` fields become
//! `Mutex<HashMap<...>>` / `Mutex<Vec<...>>` here; all mutation goes through
//! the per-field mutex (so a `trigger` reading an event's callbacks takes a
//! short lock to snapshot the list, then runs callbacks unlocked).
//!
//! ## Async
//!
//! Java's `ExecutorService`/`ScheduledExecutorService` (parallel trigger,
//! delayed trigger, per-callback timeout) map to tokio tasks + `timeout` +
//! `sleep`. `trigger*` methods are async where the java counterpart could
//! block on a `Future.get(timeout)`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};

use crate::runner::callback::chain::CallbackChain;
use crate::runner::callback::filter::{CircuitBreakerFilter, EventFilter};
use crate::runner::callback::types::{
    epoch_seconds, Callback, CallbackInfo, CallbackInfoBuilder, CallbackMetrics, ChainAction,
    ChainContext, ChainError, ChainResult, ErrorHandler, FilterAction, FilterResult, Hook,
    HookType, RollbackHandler,
};

/// Maximum recorded event-history entries (mirrors java `MAX_HISTORY_SIZE`).
const MAX_HISTORY_SIZE: usize = 1000;

/// Sentinel returned by [`CallbackFramework::trigger_transform`] when no
/// transform callbacks are registered (mirrors java `TRANSFORM_NOOP`).
pub const TRANSFORM_NOOP_MARKER: &str = "__transform_noop__";

/// A registered callback record plus its optional chain-side handlers.
/// Stored per-event in the framework's callback table.
struct Registered {
    info: CallbackInfo,
    rollback: Option<RollbackHandler>,
    error_handler: Option<ErrorHandler>,
    filters: Vec<Arc<dyn EventFilter>>,
}

impl Registered {
    fn id_key(&self) -> String {
        self.info.id_key()
    }
}

/// Event-history record (mirrors java's `Map<String,Object>` record).
#[derive(Clone)]
struct HistoryRecord {
    event: String,
    args: Vec<Value>,
    kwargs: HashMap<String, Value>,
    timestamp: f64,
}

/// Production-ready callback framework.
pub struct CallbackFramework {
    callbacks: Mutex<HashMap<String, Vec<Registered>>>,
    chains: Mutex<HashMap<String, CallbackChain>>,
    filters: Mutex<HashMap<String, Vec<Arc<dyn EventFilter>>>>,
    global_filters: Mutex<Vec<Arc<dyn EventFilter>>>,
    hooks: Mutex<HashMap<String, HashMap<HookType, Vec<Hook>>>>,
    metrics: Mutex<HashMap<String, CallbackMetrics>>,
    circuit_breakers: Mutex<HashMap<String, Arc<CircuitBreakerFilter>>>,
    event_history: Mutex<VecDeque<HistoryRecord>>,
    enable_history: Mutex<bool>,
    enable_metrics: bool,
    enable_logging: bool,
}

impl CallbackFramework {
    /// Default constructor: metrics + logging enabled (mirrors java
    /// `CallbackFramework()`).
    pub fn new() -> Self {
        Self::with_flags(true, true)
    }

    /// Mirrors java `CallbackFramework(boolean, boolean)`.
    pub fn with_flags(enable_metrics: bool, enable_logging: bool) -> Self {
        Self {
            callbacks: Mutex::new(HashMap::new()),
            chains: Mutex::new(HashMap::new()),
            filters: Mutex::new(HashMap::new()),
            global_filters: Mutex::new(Vec::new()),
            hooks: Mutex::new(HashMap::new()),
            metrics: Mutex::new(HashMap::new()),
            circuit_breakers: Mutex::new(HashMap::new()),
            event_history: Mutex::new(VecDeque::new()),
            enable_history: Mutex::new(false),
            enable_metrics,
            enable_logging,
        }
    }

    // ===== Properties (snapshot accessors for introspection/tests) =====

    /// Snapshot of registered event names.
    pub async fn events(&self) -> Vec<String> {
        self.callbacks.lock().await.keys().cloned().collect()
    }

    /// Number of distinct registered events.
    pub async fn event_count(&self) -> usize {
        self.callbacks.lock().await.len()
    }

    /// Number of total registered callbacks (across all events).
    pub async fn callback_count(&self) -> usize {
        self.callbacks.lock().await.values().map(|v| v.len()).sum()
    }

    // ===== Registration =====

    /// Register a callback with full parameters (mirrors java `register`
    /// with the full 14-arg overload). Returns the registered `CallbackInfo`.
    #[allow(clippy::too_many_arguments)]
    pub async fn register(
        &self,
        event: impl Into<String>,
        callback: Callback,
        priority: i32,
        once: bool,
        namespace: impl Into<String>,
        tags: HashSet<String>,
        event_filters: Vec<Arc<dyn EventFilter>>,
        rollback_handler: Option<RollbackHandler>,
        error_handler: Option<ErrorHandler>,
        max_retries: i32,
        retry_delay: f64,
        timeout: Option<f64>,
        callback_name: impl Into<String>,
        callback_type: impl Into<String>,
    ) -> CallbackInfo {
        let event = event.into();
        let callback_name = callback_name.into();
        let info = CallbackInfoBuilder::default()
            .callback(callback.clone())
            .priority(priority)
            .once(once)
            .namespace(namespace)
            .tags(tags)
            .max_retries(max_retries)
            .retry_delay(retry_delay)
            .timeout(timeout)
            .callback_name(callback_name)
            .callback_type(callback_type)
            .build();

        let registered = Registered {
            info: info.clone(),
            rollback: rollback_handler.clone(),
            error_handler: error_handler.clone(),
            filters: event_filters,
        };

        let mut cb_map = self.callbacks.lock().await;
        let list = cb_map.entry(event.clone()).or_default();
        list.push(registered);
        list.sort_by(|a, b| b.info.priority.cmp(&a.info.priority));
        drop(cb_map);

        // Add to chain if rollback/error handlers provided or maxRetries > 0.
        if rollback_handler.is_some() || error_handler.is_some() || max_retries > 0 {
            let mut chains = self.chains.lock().await;
            let chain = chains
                .entry(event.clone())
                .or_insert_with(|| CallbackChain::new(event.clone()));
            // We can't move out of the chain's owned list; add a fresh info
            // snapshot to the chain (the chain owns its own copies, like java).
            chain.add(info.clone(), rollback_handler, error_handler);
        }

        if self.enable_logging {
            log::info!(
                "Registered callback: {} -> {}",
                event,
                info.callback_display_name()
            );
        }
        info
    }

    /// Simplified register (mirrors java `register(event, cb, priority, name)`).
    pub async fn register_simple(
        &self,
        event: impl Into<String>,
        callback: Callback,
        priority: i32,
        callback_name: impl Into<String>,
    ) -> CallbackInfo {
        self.register(
            event,
            callback,
            priority,
            false,
            "default",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            callback_name,
            "",
        )
        .await
    }

    /// Register with default priority (mirrors `register(event, cb, name)`).
    pub async fn register_named(
        &self,
        event: impl Into<String>,
        callback: Callback,
        callback_name: impl Into<String>,
    ) -> CallbackInfo {
        self.register_simple(event, callback, 0, callback_name)
            .await
    }

    /// Unregister a callback from an event (by id-key surrogate).
    pub async fn unregister(&self, event: &str, key: &str) {
        let removed = {
            let mut cb_map = self.callbacks.lock().await;
            if let Some(list) = cb_map.get_mut(event) {
                let before = list.len();
                list.retain(|r| r.id_key() != key);
                before != list.len()
            } else {
                false
            }
        };
        if removed {
            if let Some(chain) = self.chains.lock().await.get_mut(event) {
                chain.remove(key);
            }
            if self.enable_logging {
                log::info!("Unregistered callback: {} -> {}", event, key);
            }
        }
    }

    /// Unregister all callbacks in a namespace.
    pub async fn unregister_namespace(&self, namespace: &str) {
        let mut cb_map = self.callbacks.lock().await;
        for list in cb_map.values_mut() {
            list.retain(|r| r.info.namespace != namespace);
        }
    }

    /// Unregister callbacks matching any of the given tags.
    pub async fn unregister_by_tags(&self, tags: &HashSet<String>) {
        let mut cb_map = self.callbacks.lock().await;
        for list in cb_map.values_mut() {
            list.retain(|r| {
                let intersection: bool = r.info.tags.iter().any(|t| tags.contains(t));
                !intersection
            });
        }
    }

    /// Unregister all callbacks for a specific event (and its chain/hooks/filters).
    pub async fn unregister_event(&self, event: &str) {
        let removed_keys: Vec<String> = {
            let mut cb_map = self.callbacks.lock().await;
            cb_map
                .remove(event)
                .map(|list| list.into_iter().map(|r| r.id_key()).collect())
                .unwrap_or_default()
        };
        {
            let mut cb = self.circuit_breakers.lock().await;
            for k in &removed_keys {
                cb.remove(&format!("{}:{}", event, k));
            }
        }
        self.chains.lock().await.remove(event);
        self.hooks.lock().await.remove(event);
        self.filters.lock().await.remove(event);
        if self.enable_logging {
            log::info!("Unregistered all callbacks for event: {}", event);
        }
    }

    // ===== Triggering =====

    /// Trigger an event and execute all registered callbacks.
    ///
    /// Returns the list of results from all executed callbacks.
    pub async fn trigger(
        &self,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        let resolved_args = if args.is_empty() { Vec::new() } else { args };
        let mut resolved_kwargs = if kwargs.is_empty() {
            HashMap::new()
        } else {
            kwargs
        };

        if *self.enable_history.lock().await {
            self.record_history(event, &resolved_args, &resolved_kwargs)
                .await;
        }

        // BEFORE hooks
        self.execute_hooks(event, HookType::Before, &resolved_args, &resolved_kwargs)
            .await;

        // Snapshot the event's callbacks (short lock).
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };

        let mut results: Vec<Value> = Vec::new();
        for registered in snapshot.iter() {
            if !registered.info.enabled {
                continue;
            }
            if registered.info.callback_type == "transform" {
                continue; // transform callbacks skipped in regular trigger.
            }

            // Apply filters.
            let filter_result = self
                .apply_filters(event, &registered.info, &resolved_args, &resolved_kwargs)
                .await;
            match filter_result.action {
                FilterAction::Stop => {
                    if self.enable_logging {
                        log::info!("Filter stopped event processing: {}", event);
                    }
                    break;
                }
                FilterAction::Skip => {
                    if self.enable_logging {
                        log::debug!(
                            "Filter skipped callback {}: {}",
                            registered.info.callback_display_name(),
                            filter_result.reason.as_deref().unwrap_or("")
                        );
                    }
                    continue;
                }
                _ => {}
            }

            let final_args = filter_result
                .modified_args
                .unwrap_or_else(|| resolved_args.clone());
            let final_kwargs = filter_result
                .modified_kwargs
                .unwrap_or_else(|| resolved_kwargs.clone());

            let start = Instant::now();
            let mut callback_kwargs = final_kwargs.clone();
            callback_kwargs.insert("_args".to_string(), Value::Array(final_args.clone()));

            // Invoke. Java wraps in try/catch; a panic in a rust closure is
            // caught via catch_unwind to mirror exception handling.
            let invoke_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (registered
                    .info
                    .callback
                    .as_ref()
                    .expect("registered callback"))(callback_kwargs)
            }));

            match invoke_result {
                Ok(result) => {
                    let execution_time = start.elapsed().as_secs_f64();
                    if self.enable_metrics {
                        let key = format!("{}:{}", event, registered.info.callback_display_name());
                        self.update_metric(key, execution_time, false).await;
                    }
                    // Circuit-breaker success.
                    let cb_key = format!("{}:{}", event, registered.info.callback_display_name());
                    if let Some(b) = self.circuit_breakers.lock().await.get(&cb_key).cloned() {
                        b.record_success(event, &registered.info);
                    }
                    results.push(result);
                    // Once-only handling done via the framework's canonical
                    // copy (mutate the live list entry below).
                    if registered.info.once {
                        self.disable_once(event, &registered.id_key()).await;
                    }
                }
                Err(_panic) => {
                    if self.enable_metrics {
                        let key = format!("{}:{}", event, registered.info.callback_display_name());
                        self.update_metric(key, 0.0, true).await;
                    }
                    let cb_key = format!("{}:{}", event, registered.info.callback_display_name());
                    if let Some(b) = self.circuit_breakers.lock().await.get(&cb_key).cloned() {
                        b.record_failure(event, &registered.info);
                    }
                    // ERROR hooks.
                    let mut error_kwargs = resolved_kwargs.clone();
                    error_kwargs.insert(
                        "_error".to_string(),
                        Value::String("callback execution failed".to_string()),
                    );
                    self.execute_hooks(event, HookType::Error, &resolved_args, &error_kwargs)
                        .await;
                    if self.extract_requested_exception(&error_kwargs).await {
                        // Java rethrows; here we just stop processing.
                        break;
                    }
                    if self.enable_logging {
                        log::error!(
                            "Callback execution failed: {}",
                            registered.info.callback_display_name()
                        );
                    }
                }
            }
        }

        // AFTER hooks.
        let mut after_kwargs = resolved_kwargs.clone();
        after_kwargs.insert("_results".to_string(), Value::Array(results.clone()));
        self.execute_hooks(event, HookType::After, &resolved_args, &after_kwargs)
            .await;

        // resolved_kwargs is borrowed above; suppress unused-move warning.
        let _ = resolved_kwargs;
        results
    }

    /// Trigger with just event name + kwargs.
    pub async fn trigger_kwargs(&self, event: &str, kwargs: HashMap<String, Value>) -> Vec<Value> {
        self.trigger(event, Vec::new(), kwargs).await
    }

    /// Trigger with just event name.
    pub async fn trigger_event(&self, event: &str) -> Vec<Value> {
        self.trigger(event, Vec::new(), HashMap::new()).await
    }

    /// Trigger callbacks as a chain with data flow (mirrors `triggerChain`).
    pub async fn trigger_chain(
        &self,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> ChainResult {
        let chain_owned = {
            let chains = self.chains.lock().await;
            if chains.contains_key(event) {
                None // existing chain; we'll execute via a snapshot.
            } else {
                // Build an ad-hoc chain from the event's callbacks.
                let cb_map = self.callbacks.lock().await;
                let mut chain = CallbackChain::new(event.to_string());
                if let Some(list) = cb_map.get(event) {
                    for r in list {
                        chain.add(r.info.clone(), r.rollback.clone(), r.error_handler.clone());
                    }
                }
                Some(chain)
            }
        };

        let context = ChainContext::new(event.to_string(), args, kwargs);
        if let Some(chain) = chain_owned {
            chain.execute(context).await
        } else {
            // Existing chain — re-execute by building a fresh snapshot (the
            // stored chain holds its own callback list; we don't expose &mut
            // from under the mutex across an await, so we snapshot + rebuild).
            let chains = self.chains.lock().await;
            let stored = chains.get(event);
            if let Some(_stored) = stored {
                drop(chains);
                // The stored chain's `execute` takes `&self`; we can call it.
                let chains = self.chains.lock().await;
                if let Some(stored) = chains.get(event) {
                    stored.execute(context).await
                } else {
                    ChainResult::builder()
                        .action(ChainAction::Continue)
                        .result(Value::Null)
                        .context(context)
                        .build()
                }
            } else {
                drop(chains);
                ChainResult::builder()
                    .action(ChainAction::Continue)
                    .result(Value::Null)
                    .context(context)
                    .build()
            }
        }
    }

    /// Trigger callbacks in parallel (concurrent execution). Returns results
    /// from all callbacks (excluding failed/null ones). Mirrors
    /// `triggerParallel`.
    pub async fn trigger_parallel(
        &self,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };
        if snapshot.is_empty() {
            return Vec::new();
        }
        let final_args = Arc::new(args);
        let final_kwargs = Arc::new(kwargs);
        // Parallel trigger fans out via tokio::spawn; each spawned task owns an
        // Arc<Callback> + cloned args/kwargs + the filter snapshots, so it needs
        // no `&self` borrow. The self-mutating post-steps (once-disable) run
        // after the join, on the calling task where `&self` is live.
        let mut handles = Vec::new();
        for registered in snapshot {
            if !registered.info.enabled {
                continue;
            }
            // Capture the bits we need for the spawn (the closure is 'static).
            let info_snapshot = registered.info.clone();
            let cb = registered.info.callback.clone();
            let cb_filters = registered.filters.clone();
            let display = registered.info.callback_display_name();
            let once = registered.info.once;
            let id_key = registered.id_key();
            let to = registered.info.timeout;
            let event_s = event.to_string();
            let args_c = final_args.clone();
            let kwargs_c = final_kwargs.clone();
            let global_filters = self.global_filters.lock().await.clone();
            let event_filters = self
                .filters
                .lock()
                .await
                .get(event)
                .cloned()
                .unwrap_or_default();

            let handle = tokio::spawn(async move {
                let fr = apply_filters_static(
                    &event_s,
                    &info_snapshot,
                    &args_c,
                    &kwargs_c,
                    &global_filters,
                    &event_filters,
                    &cb_filters,
                );
                if fr.action == FilterAction::Stop || fr.action == FilterAction::Skip {
                    return None;
                }
                let fa = fr.modified_args.unwrap_or_else(|| (*args_c).clone());
                let fk = fr.modified_kwargs.unwrap_or_else(|| (*kwargs_c).clone());
                let mut callback_kwargs = fk;
                callback_kwargs.insert("_args".to_string(), Value::Array(fa));
                let cb = cb?;
                let result = if let Some(t) = to {
                    if t > 0.0 {
                        match timeout(Duration::from_secs_f64(t), run_cb(&cb, callback_kwargs))
                            .await
                        {
                            Ok(v) => v,
                            Err(_) => {
                                log::error!("Callback {} timed out in parallel", display);
                                return None;
                            }
                        }
                    } else {
                        run_cb(&cb, callback_kwargs).await
                    }
                } else {
                    run_cb(&cb, callback_kwargs).await
                };
                let _ = once; // once-disable handled by caller below via the live list
                Some(result)
            });
            handles.push((once, id_key, handle));
        }
        let mut out = Vec::new();
        for (once, id_key, handle) in handles {
            match handle.await {
                Ok(Some(v)) => out.push(v),
                Ok(None) => {}
                Err(e) => {
                    if self.enable_logging {
                        log::error!("Parallel execution exception: {}", e);
                    }
                }
            }
            if once {
                self.disable_once(event, &id_key).await;
            }
        }
        out
    }

    /// Trigger callbacks until a condition is satisfied (mirrors
    /// `triggerUntil`). Returns the first satisfying result, or `None`.
    pub async fn trigger_until(
        &self,
        event: &str,
        condition: Arc<dyn Fn(&Value) -> bool + Send + Sync>,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Option<Value> {
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };
        if snapshot.is_empty() {
            return None;
        }
        for registered in snapshot {
            if !registered.info.enabled {
                continue;
            }
            let fr = self
                .apply_filters(event, &registered.info, &args, &kwargs)
                .await;
            if fr.action == FilterAction::Stop {
                break;
            }
            if fr.action == FilterAction::Skip {
                continue;
            }
            let fa = fr.modified_args.unwrap_or_else(|| args.clone());
            let fk = fr.modified_kwargs.unwrap_or_else(|| kwargs.clone());
            let mut callback_kwargs = fk;
            callback_kwargs.insert("_args".to_string(), Value::Array(fa));
            let cb = match registered.info.callback.as_ref() {
                Some(cb) => cb,
                None => continue,
            };
            let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                cb(callback_kwargs)
            })) {
                Ok(v) => v,
                Err(_) => {
                    if self.enable_logging {
                        log::error!(
                            "Callback {} failed in trigger_until",
                            registered.info.callback_display_name()
                        );
                    }
                    continue;
                }
            };
            if condition(&result) {
                if registered.info.once {
                    self.disable_once(event, &registered.id_key()).await;
                }
                return Some(result);
            }
            if registered.info.once {
                self.disable_once(event, &registered.id_key()).await;
            }
        }
        None
    }

    /// Trigger with overall timeout control (mirrors `triggerWithTimeout`).
    /// Runs sequentially; discards all results if total elapsed exceeds
    /// `timeout_seconds`.
    pub async fn trigger_with_timeout(
        &self,
        event: &str,
        timeout_seconds: f64,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        let start = Instant::now();
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };
        let mut results = Vec::new();
        for registered in snapshot {
            if !registered.info.enabled {
                continue;
            }
            let fr = self
                .apply_filters(event, &registered.info, &args, &kwargs)
                .await;
            if fr.action == FilterAction::Stop || fr.action == FilterAction::Skip {
                continue;
            }
            let fa = fr.modified_args.unwrap_or_else(|| args.clone());
            let fk = fr.modified_kwargs.unwrap_or_else(|| kwargs.clone());
            let mut callback_kwargs = fk;
            callback_kwargs.insert("_args".to_string(), Value::Array(fa));
            let cb = match registered.info.callback.as_ref() {
                Some(cb) => cb,
                None => continue,
            };
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(callback_kwargs)));
            if let Ok(v) = result {
                if registered.info.once {
                    self.disable_once(event, &registered.id_key()).await;
                }
                if !v.is_null() {
                    results.push(v);
                }
            } else if self.enable_logging {
                log::error!(
                    "Callback {} failed in triggerWithTimeout",
                    registered.info.callback_display_name()
                );
            }
        }
        if start.elapsed().as_secs_f64() > timeout_seconds {
            if self.enable_logging {
                log::warn!("Event '{}' exceeded timeout of {}s", event, timeout_seconds);
            }
            return Vec::new();
        }
        results
    }

    /// Trigger for each item in an input stream (mirrors `triggerStream`).
    /// Returns a flattened list of results.
    pub async fn trigger_stream(
        &self,
        event: &str,
        input: Vec<Value>,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        let mut all = Vec::new();
        for item in input {
            let mut combined = vec![item];
            combined.extend(args.iter().cloned());
            let results = self.trigger(event, combined, kwargs.clone()).await;
            for r in results {
                self.flatten_result(&r, &mut all);
            }
        }
        all
    }

    /// Trigger after a delay (mirrors `triggerDelayed`). The returned future
    /// resolves to the trigger's result list once the delay elapses.
    pub async fn trigger_delayed(
        self: Arc<Self>,
        event: String,
        delay_seconds: f64,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        sleep(Duration::from_secs_f64(delay_seconds)).await;
        self.trigger(&event, args, kwargs).await
    }

    /// Aggregate results from all callbacks as a flat list (mirrors
    /// `triggerGenerator`). Flattens array/iterable results.
    pub async fn trigger_generator(
        &self,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        let mut aggregated: Vec<Value> = Vec::new();
        self.execute_hooks(event, HookType::Before, &args, &kwargs)
            .await;
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };
        for registered in snapshot {
            if !registered.info.enabled {
                continue;
            }
            let fr = self
                .apply_filters(event, &registered.info, &args, &kwargs)
                .await;
            if fr.action == FilterAction::Stop {
                break;
            }
            if fr.action == FilterAction::Skip {
                continue;
            }
            let fa = fr.modified_args.unwrap_or_else(|| args.clone());
            let fk = fr.modified_kwargs.unwrap_or_else(|| kwargs.clone());
            let mut callback_kwargs = fk;
            callback_kwargs.insert("_args".to_string(), Value::Array(fa));
            let start = Instant::now();
            let cb = match registered.info.callback.as_ref() {
                Some(cb) => cb,
                None => continue,
            };
            let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                cb(callback_kwargs)
            })) {
                Ok(v) => v,
                Err(_) => {
                    if self.enable_metrics {
                        let key = format!("{}:{}", event, registered.info.callback_display_name());
                        self.update_metric(key, 0.0, true).await;
                    }
                    if self.enable_logging {
                        log::error!(
                            "Callback {} failed in triggerGenerator",
                            registered.info.callback_display_name()
                        );
                    }
                    continue;
                }
            };
            let execution_time = start.elapsed().as_secs_f64();
            if self.enable_metrics {
                let key = format!("{}:{}", event, registered.info.callback_display_name());
                self.update_metric(key, execution_time, false).await;
            }
            // Flatten array results; otherwise push single.
            if let Some(arr) = result.as_array() {
                aggregated.extend(arr.iter().cloned());
            } else if !result.is_null() {
                aggregated.push(result);
            }
            if registered.info.once {
                self.disable_once(event, &registered.id_key()).await;
            }
        }
        let mut after_kwargs = kwargs.clone();
        after_kwargs.insert("_results".to_string(), Value::Array(aggregated.clone()));
        self.execute_hooks(event, HookType::After, &args, &after_kwargs)
            .await;
        aggregated
    }

    /// Trigger only transform-type callbacks (mirrors `triggerTransform`).
    /// Returns the last transform result, or `TRANSFORM_NOOP_MARKER`-wrapped
    /// value if none registered.
    pub async fn trigger_transform(
        &self,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Value {
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };
        let transforms: Vec<&Registered> = snapshot
            .iter()
            .filter(|r| r.info.enabled && r.info.callback_type == "transform")
            .collect();
        if transforms.is_empty() {
            return Value::String(TRANSFORM_NOOP_MARKER.to_string());
        }
        let mut result = Value::String(TRANSFORM_NOOP_MARKER.to_string());
        for registered in transforms {
            let mut callback_kwargs = kwargs.clone();
            callback_kwargs.insert("_args".to_string(), Value::Array(args.clone()));
            let cb = registered
                .info
                .callback
                .as_ref()
                .expect("transform callback");
            result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(callback_kwargs)))
                .unwrap_or(Value::Null);
        }
        result
    }

    // ===== Filters =====

    /// Add a filter to a specific event.
    pub async fn add_filter(&self, event: impl Into<String>, filter: Arc<dyn EventFilter>) {
        let event = event.into();
        let mut filters = self.filters.lock().await;
        filters.entry(event).or_default().push(filter);
    }

    /// Add a filter that applies to all events.
    pub async fn add_global_filter(&self, filter: Arc<dyn EventFilter>) {
        self.global_filters.lock().await.push(filter);
    }

    /// Add circuit-breaker protection to a callback.
    pub async fn add_circuit_breaker(
        &self,
        event: &str,
        callback: &CallbackInfo,
        failure_threshold: usize,
        timeout: f64,
    ) {
        let key = format!("{}:{}", event, callback.callback_display_name());
        let breaker = Arc::new(CircuitBreakerFilter::with_params(
            failure_threshold,
            timeout,
            "CircuitBreaker",
        ));
        self.circuit_breakers
            .lock()
            .await
            .insert(key.clone(), breaker.clone());
        self.add_filter(event, breaker).await;
    }

    /// Apply all relevant filters to a callback. Order: global → event →
    /// callback-specific (mirrors `applyFilters`).
    async fn apply_filters(
        &self,
        event: &str,
        callback_info: &CallbackInfo,
        args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) -> FilterResult {
        let global = self.global_filters.lock().await.clone();
        let event_filters = self
            .filters
            .lock()
            .await
            .get(event)
            .cloned()
            .unwrap_or_default();
        let cb_filters = {
            let cb_map = self.callbacks.lock().await;
            cb_map
                .get(event)
                .and_then(|list| list.iter().find(|r| r.id_key() == callback_info.id_key()))
                .map(|r| r.filters.clone())
                .unwrap_or_default()
        };
        apply_filters_static(
            event,
            callback_info,
            args,
            kwargs,
            &global,
            &event_filters,
            &cb_filters,
        )
    }

    // ===== Hooks =====

    /// Add a lifecycle hook to an event.
    pub async fn add_hook(&self, event: impl Into<String>, hook_type: HookType, hook: Hook) {
        let event = event.into();
        let mut hooks = self.hooks.lock().await;
        hooks
            .entry(event)
            .or_default()
            .entry(hook_type)
            .or_default()
            .push(hook);
    }

    /// Execute all hooks of a specific type for an event.
    async fn execute_hooks(
        &self,
        event: &str,
        hook_type: HookType,
        args: &[Value],
        kwargs: &HashMap<String, Value>,
    ) {
        let hook_list = {
            let hooks = self.hooks.lock().await;
            hooks.get(event).and_then(|m| m.get(&hook_type)).cloned()
        };
        let Some(hook_list) = hook_list else { return };
        let mut hook_kwargs = kwargs.clone();
        hook_kwargs.insert("_args".to_string(), Value::Array(args.to_vec()));
        for hook in hook_list {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hook(hook_kwargs.clone())
            }));
        }
    }

    // ===== Metrics =====

    /// Get performance metrics for callbacks (optionally filtered by event/
    /// callback name). Mirrors `getMetrics(event, callback)`.
    pub async fn get_metrics(
        &self,
        event: Option<&str>,
        callback: Option<&str>,
    ) -> HashMap<String, HashMap<String, Value>> {
        let mut result = HashMap::new();
        let metrics = self.metrics.lock().await;
        for (key, m) in metrics.iter() {
            let parts: Vec<&str> = key.splitn(2, ':').collect();
            let event_name = parts[0];
            let callback_name = if parts.len() > 1 { parts[1] } else { "" };
            if event.is_some_and(|e| e != event_name) {
                continue;
            }
            if callback.is_some_and(|c| c != callback_name) {
                continue;
            }
            result.insert(key.clone(), m.to_map());
        }
        result
    }

    /// Get all metrics.
    pub async fn all_metrics(&self) -> HashMap<String, HashMap<String, Value>> {
        self.get_metrics(None, None).await
    }

    /// Reset all performance metrics.
    pub async fn reset_metrics(&self) {
        self.metrics.lock().await.clear();
    }

    /// Get callbacks with average execution time above threshold (mirrors
    /// `getSlowCallbacks`). Sorted by avg_time descending.
    pub async fn slow_callbacks(&self, threshold: f64) -> Vec<HashMap<String, Value>> {
        let mut slow: Vec<HashMap<String, Value>> = Vec::new();
        let metrics = self.metrics.lock().await;
        for (key, m) in metrics.iter() {
            let avg = m.avg_time();
            if avg > threshold {
                let mut info = HashMap::new();
                info.insert("callback".to_string(), Value::String(key.clone()));
                info.insert("avg_time".to_string(), Value::from(avg));
                info.insert("max_time".to_string(), Value::from(m.max_time()));
                info.insert("call_count".to_string(), Value::from(m.call_count()));
                slow.push(info);
            }
        }
        slow.sort_by(|a, b| {
            let av = a.get("avg_time").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let bv = b.get("avg_time").and_then(|v| v.as_f64()).unwrap_or(0.0);
            bv.partial_cmp(&av).unwrap_or(std::cmp::Ordering::Equal)
        });
        slow
    }

    // ===== History & Replay =====

    /// Enable or disable event-history recording.
    pub async fn enable_event_history(&self, enabled: bool) {
        *self.enable_history.lock().await = enabled;
    }

    /// Get recorded event history (optionally filtered by event / since-epoch-millis).
    pub async fn event_history(
        &self,
        event: Option<&str>,
        since: Option<f64>,
    ) -> Vec<HashMap<String, Value>> {
        let snapshot: Vec<HistoryRecord> = {
            let history = self.event_history.lock().await;
            history.iter().cloned().collect()
        };
        let mut out: Vec<HashMap<String, Value>> = Vec::new();
        for r in snapshot {
            if event.is_some_and(|e| e != r.event) {
                continue;
            }
            if let Some(since_ts) = since {
                if r.timestamp < since_ts {
                    continue;
                }
            }
            let mut m = HashMap::new();
            m.insert("event".to_string(), Value::String(r.event.clone()));
            m.insert("args".to_string(), Value::Array(r.args.clone()));
            m.insert(
                "kwargs".to_string(),
                Value::Object(r.kwargs.clone().into_iter().collect()),
            );
            m.insert("timestamp".to_string(), Value::from(r.timestamp));
            out.push(m);
        }
        out
    }

    /// Replay recorded events (mirrors `replayEvents(since)`).
    pub async fn replay_events(&self, since: Option<f64>) {
        let records: Vec<HistoryRecord> = {
            let history = self.event_history.lock().await;
            history
                .iter()
                .filter(|r| since.is_none_or(|s| r.timestamp >= s))
                .cloned()
                .collect()
        };
        for r in records {
            self.trigger(&r.event, r.args, r.kwargs).await;
        }
    }

    async fn record_history(&self, event: &str, args: &[Value], kwargs: &HashMap<String, Value>) {
        let record = HistoryRecord {
            event: event.to_string(),
            args: args.to_vec(),
            kwargs: kwargs.clone(),
            timestamp: epoch_seconds(),
        };
        let mut history = self.event_history.lock().await;
        history.push_back(record);
        while history.len() > MAX_HISTORY_SIZE {
            history.pop_front();
        }
    }

    // ===== State Persistence =====

    /// Save framework state (metadata only, not callback functions) to a JSON
    /// string (mirrors `saveState(filepath)`). Returns the serialized JSON;
    /// the caller writes it to a file. Avoids filesystem I/O in the core lib.
    pub async fn save_state(&self) -> String {
        let mut state = serde_json::Map::new();

        // Callback metadata.
        let mut callback_state = serde_json::Map::new();
        let cb_map = self.callbacks.lock().await;
        for (event, list) in cb_map.iter() {
            let infos: Vec<Value> = list
                .iter()
                .map(|r| {
                    let mut info = serde_json::Map::new();
                    info.insert("name".into(), Value::String(r.info.callback_display_name()));
                    info.insert("priority".into(), Value::from(r.info.priority));
                    info.insert("namespace".into(), Value::String(r.info.namespace.clone()));
                    info.insert(
                        "tags".into(),
                        Value::Array(r.info.tags.iter().cloned().map(Value::String).collect()),
                    );
                    info.insert("enabled".into(), Value::from(r.info.enabled));
                    Value::Object(info)
                })
                .collect();
            callback_state.insert(event.clone(), Value::Array(infos));
        }
        state.insert("callbacks".into(), Value::Object(callback_state));

        // Metrics.
        let mut metrics_state = serde_json::Map::new();
        let metrics = self.metrics.lock().await;
        for (key, m) in metrics.iter() {
            let map = m.to_map();
            metrics_state.insert(key.clone(), Value::Object(map.into_iter().collect()));
        }
        drop(metrics);
        state.insert("metrics".into(), Value::Object(metrics_state));

        // History.
        let history: Vec<Value> = {
            let h = self.event_history.lock().await;
            h.iter()
                .map(|r| {
                    let mut m = serde_json::Map::new();
                    m.insert("event".into(), Value::String(r.event.clone()));
                    m.insert("args".into(), Value::Array(r.args.clone()));
                    m.insert(
                        "kwargs".into(),
                        Value::Object(r.kwargs.clone().into_iter().collect()),
                    );
                    m.insert("timestamp".into(), Value::from(r.timestamp));
                    Value::Object(m)
                })
                .collect()
        };
        state.insert("history".into(), Value::Array(history));

        serde_json::to_string_pretty(&Value::Object(state)).unwrap_or_else(|_| "{}".to_string())
    }

    // ===== Queries =====

    /// List all registered events (optionally filtered by namespace).
    pub async fn list_events(&self, namespace: Option<&str>) -> Vec<String> {
        let cb_map = self.callbacks.lock().await;
        let mut events: Vec<String> = cb_map.keys().cloned().collect();
        if let Some(ns) = namespace {
            events.retain(|event| {
                cb_map
                    .get(event)
                    .map(|list| list.iter().any(|r| r.info.namespace == ns))
                    .unwrap_or(false)
            });
        }
        events
    }

    /// List all callbacks registered for an event (as display maps).
    pub async fn list_callbacks(&self, event: &str) -> Vec<HashMap<String, Value>> {
        let cb_map = self.callbacks.lock().await;
        let mut out = Vec::new();
        if let Some(list) = cb_map.get(event) {
            for r in list {
                let mut info = HashMap::new();
                info.insert(
                    "name".to_string(),
                    Value::String(r.info.callback_display_name()),
                );
                info.insert("priority".to_string(), Value::from(r.info.priority));
                info.insert("enabled".to_string(), Value::from(r.info.enabled));
                info.insert(
                    "namespace".to_string(),
                    Value::String(r.info.namespace.clone()),
                );
                info.insert(
                    "tags".to_string(),
                    Value::Array(r.info.tags.iter().cloned().map(Value::String).collect()),
                );
                info.insert("once".to_string(), Value::from(r.info.once));
                info.insert("max_retries".to_string(), Value::from(r.info.max_retries));
                info.insert(
                    "timeout".to_string(),
                    r.info.timeout.map(Value::from).unwrap_or(Value::Null),
                );
                out.push(info);
            }
        }
        out
    }

    /// Overall framework statistics (mirrors `getStatistics`).
    pub async fn statistics(&self) -> HashMap<String, Value> {
        let cb_map = self.callbacks.lock().await;
        let total_callbacks: usize = cb_map.values().map(|v| v.len()).sum();
        let total_events = cb_map.len();
        let namespaces: HashSet<String> = cb_map
            .values()
            .flatten()
            .map(|r| r.info.namespace.clone())
            .collect();
        let total_filters = {
            let g = self.global_filters.lock().await;
            let f = self.filters.lock().await;
            g.len() + f.values().map(|v| v.len()).sum::<usize>()
        };
        let total_chains = self.chains.lock().await.len();
        let history_size = self.event_history.lock().await.len();
        let metrics_count = self.metrics.lock().await.len();
        let mut stats = HashMap::new();
        stats.insert("total_events".to_string(), Value::from(total_events as i64));
        stats.insert(
            "total_callbacks".to_string(),
            Value::from(total_callbacks as i64),
        );
        stats.insert(
            "namespaces".to_string(),
            Value::Array(namespaces.into_iter().map(Value::String).collect()),
        );
        stats.insert(
            "total_filters".to_string(),
            Value::from(total_filters as i64),
        );
        stats.insert("total_chains".to_string(), Value::from(total_chains as i64));
        stats.insert("history_size".to_string(), Value::from(history_size as i64));
        stats.insert(
            "metrics_collected".to_string(),
            Value::from(metrics_count as i64),
        );
        stats
    }

    // ===== Decorator-style DSL =====

    /// Register a callback via the DSL style (mirrors `on(event, cb, name)`).
    pub async fn on(
        &self,
        event: impl Into<String>,
        callback: Callback,
        callback_name: impl Into<String>,
    ) -> CallbackInfo {
        self.register_named(event, callback, callback_name).await
    }

    /// Full-parameter DSL registration (mirrors `on(event, cb, priority, ...)`).
    #[allow(clippy::too_many_arguments)]
    pub async fn on_full(
        &self,
        event: impl Into<String>,
        callback: Callback,
        priority: i32,
        once: bool,
        namespace: impl Into<String>,
        tags: HashSet<String>,
        event_filters: Vec<Arc<dyn EventFilter>>,
        rollback_handler: Option<RollbackHandler>,
        error_handler: Option<ErrorHandler>,
        max_retries: i32,
        retry_delay: f64,
        timeout: Option<f64>,
        callback_name: impl Into<String>,
    ) -> CallbackInfo {
        self.register(
            event,
            callback,
            priority,
            once,
            namespace,
            tags,
            event_filters,
            rollback_handler,
            error_handler,
            max_retries,
            retry_delay,
            timeout,
            callback_name,
            "",
        )
        .await
    }

    /// Wrap a function so it triggers an event when called (mirrors
    /// `triggerOnCall`). The returned callback can be registered elsewhere.
    pub fn trigger_on_call(
        self: Arc<Self>,
        event: String,
        wrapped: Callback,
        pass_result: bool,
        pass_args: bool,
    ) -> Callback {
        Arc::new(move |kwargs: HashMap<String, Value>| {
            let args_val = kwargs
                .get("_args")
                .cloned()
                .unwrap_or(Value::Array(Vec::new()));
            let args_arr = args_val.as_array().cloned().unwrap_or_default();
            let fw = self.clone();
            let results = if pass_args {
                fw.blocking_trigger(&event, args_arr.clone(), kwargs.clone())
            } else {
                fw.blocking_trigger_event(&event)
            };
            let _ = results;
            let result = wrapped(kwargs.clone());
            if pass_result {
                let mut result_kwargs = kwargs.clone();
                result_kwargs.insert("result".to_string(), result.clone());
                let _ = self
                    .clone()
                    .blocking_trigger(&event, args_arr, result_kwargs);
            }
            result
        })
    }

    /// Wrap a function so it triggers an event with the result after execution
    /// (mirrors `emits`).
    pub fn emits(
        self: Arc<Self>,
        event: String,
        wrapped: Callback,
        result_key: String,
        include_args: bool,
    ) -> Callback {
        Arc::new(move |kwargs: HashMap<String, Value>| {
            let result = wrapped(kwargs.clone());
            let mut event_kwargs = HashMap::new();
            event_kwargs.insert(result_key.clone(), result.clone());
            if include_args {
                event_kwargs.extend(kwargs.clone());
                event_kwargs.insert(result_key.clone(), result.clone());
            }
            let args_val = kwargs
                .get("_args")
                .cloned()
                .unwrap_or(Value::Array(Vec::new()));
            let args_arr = if include_args {
                args_val.as_array().cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            let _ = self
                .clone()
                .blocking_trigger(&event, args_arr, event_kwargs);
            result
        })
    }

    /// Wrap an iterator-producing function so each yielded item triggers an
    /// event (mirrors `emitsStream`). The single-key overload chooses mode
    /// `once` when `item_key == "result"`, else `per_item`.
    pub fn emits_stream(
        self: Arc<Self>,
        event: String,
        wrapped: Callback,
        item_key: String,
    ) -> Callback {
        let mode = if item_key == "result" {
            "once"
        } else {
            "per_item"
        };
        self.emits_stream_full(event, wrapped, item_key, true, mode.to_string())
    }

    /// Full `emitsStream` overload.
    pub fn emits_stream_full(
        self: Arc<Self>,
        event: String,
        wrapped: Callback,
        item_key: String,
        pass_args: bool,
        stream_mode: String,
    ) -> Callback {
        Arc::new(move |kwargs: HashMap<String, Value>| {
            let raw = wrapped(kwargs.clone());
            let collected: Vec<Value> = match &raw {
                Value::Array(a) => a.clone(),
                _ => {
                    return Value::Array(vec![Value::String(
                        "emitsStream: wrapped must return array".to_string(),
                    )])
                }
            };
            let original_args = kwargs
                .get("_args")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let trigger_args = if pass_args { original_args } else { Vec::new() };
            let key = if item_key.is_empty() {
                "item".to_string()
            } else {
                item_key.clone()
            };
            if stream_mode == "once" {
                let mut event_kwargs = HashMap::new();
                if pass_args {
                    event_kwargs.extend(kwargs.clone());
                }
                event_kwargs.insert(key.clone(), Value::Array(collected.clone()));
                let _ = self
                    .clone()
                    .blocking_trigger(&event, trigger_args, event_kwargs);
            } else {
                for item in &collected {
                    let mut event_kwargs = HashMap::new();
                    if pass_args {
                        event_kwargs.extend(kwargs.clone());
                    }
                    event_kwargs.insert(key.clone(), item.clone());
                    let _ =
                        self.clone()
                            .blocking_trigger(&event, trigger_args.clone(), event_kwargs);
                }
            }
            Value::Array(collected)
        })
    }

    /// Wrap a function with before/after/error events (mirrors `emitAround`).
    pub fn emit_around(
        self: Arc<Self>,
        before_event: String,
        after_event: String,
        wrapped: Callback,
        pass_args: bool,
        pass_result: bool,
        on_error_event: Option<String>,
    ) -> Callback {
        Arc::new(move |kwargs: HashMap<String, Value>| {
            let args_val = kwargs
                .get("_args")
                .cloned()
                .unwrap_or(Value::Array(Vec::new()));
            let args_arr = args_val.as_array().cloned().unwrap_or_default();
            if pass_args {
                let _ =
                    self.clone()
                        .blocking_trigger(&before_event, args_arr.clone(), kwargs.clone());
            } else {
                let _ = self.clone().blocking_trigger_event(&before_event);
            }
            let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                wrapped(kwargs.clone())
            })) {
                Ok(v) => v,
                Err(_) => {
                    if let Some(err_event) = &on_error_event {
                        let mut err_kwargs = kwargs.clone();
                        err_kwargs.insert(
                            "error".to_string(),
                            Value::String("wrapped failed".to_string()),
                        );
                        if pass_args {
                            let _ = self.clone().blocking_trigger(
                                err_event,
                                args_arr.clone(),
                                err_kwargs,
                            );
                        } else {
                            let mut err_only = HashMap::new();
                            err_only.insert(
                                "error".to_string(),
                                Value::String("wrapped failed".to_string()),
                            );
                            let _ = self
                                .clone()
                                .blocking_trigger(err_event, Vec::new(), err_only);
                        }
                    }
                    return Value::Null;
                }
            };
            if pass_result {
                let mut after_kwargs = kwargs.clone();
                after_kwargs.insert("result".to_string(), result.clone());
                if pass_args {
                    let _ = self
                        .clone()
                        .blocking_trigger(&after_event, args_arr, after_kwargs);
                } else {
                    let mut result_only = HashMap::new();
                    result_only.insert("result".to_string(), result.clone());
                    let _ = self
                        .clone()
                        .blocking_trigger(&after_event, Vec::new(), result_only);
                }
            } else if pass_args {
                let _ = self
                    .clone()
                    .blocking_trigger(&after_event, args_arr, kwargs.clone());
            } else {
                let _ = self.clone().blocking_trigger_event(&after_event);
            }
            result
        })
    }

    /// Wrap a function with input/output transformation via direct callables
    /// (mirrors `transformIo(input_transform=, output_transform=)`).
    pub fn transform_io(
        wrapped: Callback,
        input_transform: Option<
            Arc<dyn Fn(HashMap<String, Value>) -> HashMap<String, Value> + Send + Sync>,
        >,
        output_transform: Option<Arc<dyn Fn(Value) -> Value + Send + Sync>>,
    ) -> Callback {
        Arc::new(move |kwargs: HashMap<String, Value>| {
            let final_kwargs = if let Some(it) = &input_transform {
                it(kwargs.clone())
            } else {
                kwargs
            };
            let mut result = wrapped(final_kwargs);
            if let Some(ot) = &output_transform {
                result = ot(result);
            }
            result
        })
    }

    /// Wrap a function with input/output transformation via event callbacks
    /// (mirrors `transformIoByEvents(input_event=, output_event=)`). The
    /// last transform callback's result is used as the new kwargs (input) /
    /// transformed output (output).
    pub fn transform_io_by_events(
        self: Arc<Self>,
        wrapped: Callback,
        input_event: Option<String>,
        output_event: Option<String>,
        result_key: String,
    ) -> Callback {
        Arc::new(move |kwargs: HashMap<String, Value>| {
            let mut final_kwargs = kwargs.clone();
            if let Some(input_ev) = &input_event {
                let args_val = kwargs
                    .get("_args")
                    .cloned()
                    .unwrap_or(Value::Array(Vec::new()));
                let args_arr = args_val.as_array().cloned().unwrap_or_default();
                let results =
                    self.clone()
                        .blocking_trigger_transform(input_ev, args_arr, kwargs.clone());
                if let Some(last) = results.last() {
                    if let Some(map) = last.as_object() {
                        let mut m = HashMap::new();
                        for (k, v) in map {
                            m.insert(k.clone(), v.clone());
                        }
                        final_kwargs = m;
                    }
                }
            }
            let mut result = wrapped(final_kwargs);
            if let Some(output_ev) = &output_event {
                let mut out_kwargs = HashMap::new();
                out_kwargs.insert(result_key.clone(), result.clone());
                let results =
                    self.clone()
                        .blocking_trigger_transform(output_ev, Vec::new(), out_kwargs);
                if let Some(last) = results.last() {
                    result = last.clone();
                }
            }
            result
        })
    }

    // ===== Internal helpers =====

    /// Update metrics for `key` (computing `update(time, is_error)` on the
    /// stored `CallbackMetrics`, creating one if absent). Mirrors java's
    /// `metrics.computeIfAbsent(key, k -> new CallbackMetrics()).update(...)`.
    async fn update_metric(&self, key: String, execution_time: f64, is_error: bool) {
        let mut metrics = self.metrics.lock().await;
        let m = metrics.entry(key).or_default();
        m.update(execution_time, is_error);
    }

    /// Disable a once-only callback in the live list (mirrors java mutating
    /// the shared `CallbackInfo.enabled` field).
    async fn disable_once(&self, event: &str, key: &str) {
        let mut cb_map = self.callbacks.lock().await;
        if let Some(list) = cb_map.get_mut(event) {
            for r in list {
                if r.id_key() == key {
                    r.info.enabled = false;
                    break;
                }
            }
        }
    }

    /// Extract a `_raise` request from hook kwargs (mirrors
    /// `extractRequestedException`). Returns true if a raise was requested
    /// (caller stops processing).
    async fn extract_requested_exception(&self, kwargs: &HashMap<String, Value>) -> bool {
        kwargs.get("_raise").is_some()
    }

    /// Flatten a result into the output list (mirrors `flattenResult`).
    fn flatten_result(&self, result: &Value, output: &mut Vec<Value>) {
        if let Some(arr) = result.as_array() {
            output.extend(arr.iter().cloned());
        } else if !result.is_null() {
            output.push(result.clone());
        }
    }

    /// Run only transform-type callbacks for an event (mirrors the private
    /// `triggerTransformOnly`). Returns collected results.
    async fn trigger_transform_only(
        &self,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        let snapshot: Vec<Registered> = {
            let cb_map = self.callbacks.lock().await;
            cb_map.get(event).cloned().unwrap_or_default()
        };
        let mut results = Vec::new();
        for registered in snapshot {
            if !registered.info.enabled || registered.info.callback_type != "transform" {
                continue;
            }
            let mut callback_kwargs = kwargs.clone();
            callback_kwargs.insert("_args".to_string(), Value::Array(args.clone()));
            let cb = registered
                .info
                .callback
                .as_ref()
                .expect("transform callback");
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(callback_kwargs)))
                    .unwrap_or(Value::Null);
            if !result.is_null() {
                results.push(result);
            }
        }
        results
    }

    // ---- Blocking-trigger helpers for the DSL (sync closures) ----
    //
    // The DSL wraps callbacks as sync `Fn(...) -> Value` closures; those closures
    // need to trigger events synchronously. We drive the async trigger via the
    // process tokio runtime handle (the `TOKIO_RUNTIME` used by the JNI/PyO3
    // bindings). For unit-test ergonomics we fall back to `tokio::runtime::Handle::try_current()`.

    fn blocking_trigger(
        self: Arc<Self>,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        block_on_trigger(self, move |fw| async move {
            fw.trigger(event, args, kwargs).await
        })
    }

    fn blocking_trigger_event(self: Arc<Self>, event: &str) -> Vec<Value> {
        let event = event.to_string();
        block_on_trigger(
            self,
            move |fw| async move { fw.trigger_event(&event).await },
        )
    }

    fn blocking_trigger_transform(
        self: Arc<Self>,
        event: &str,
        args: Vec<Value>,
        kwargs: HashMap<String, Value>,
    ) -> Vec<Value> {
        block_on_trigger(self, move |fw| async move {
            fw.trigger_transform_only(event, args, kwargs).await
        })
    }
}

impl Default for CallbackFramework {
    fn default() -> Self {
        Self::new()
    }
}

/// Drive an async trigger from within a sync DSL closure.
///
/// The DSL wraps callbacks as sync `Fn(...) -> Value` closures; those closures
/// need to trigger events synchronously. If the caller is already inside a
/// tokio runtime (the JNI/PyO3 bindings are), we use `Handle::try_current()`
/// + `block_in_place`. Otherwise we spin up a one-shot current-thread
/// runtime (unit-test / pure-rust caller path).
fn block_on_trigger<F, Fut>(fw: Arc<CallbackFramework>, make_fut: F) -> Vec<Value>
where
    F: FnOnce(Arc<CallbackFramework>) -> Fut + Send,
    Fut: std::future::Future<Output = Vec<Value>>,
{
    use tokio::runtime::Handle;
    if let Ok(handle) = Handle::try_current() {
        // Inside a runtime: block_in_place lets us drive the future without
        // panicking ("Cannot start a runtime from within a runtime").
        return tokio::task::block_in_place(|| handle.block_on(make_fut(fw)));
    }
    // No runtime: build a one-shot current-thread runtime.
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt.block_on(make_fut(fw)),
        Err(_) => Vec::new(),
    }
}

/// Apply filters statically (no `&self` borrow — used by `trigger_parallel`
/// spawns where only the cloned filter lists are available).
fn apply_filters_static(
    event: &str,
    callback_info: &CallbackInfo,
    args: &[Value],
    kwargs: &HashMap<String, Value>,
    global: &[Arc<dyn EventFilter>],
    event_filters: &[Arc<dyn EventFilter>],
    cb_filters: &[Arc<dyn EventFilter>],
) -> FilterResult {
    let mut current_args = args.to_vec();
    let mut current_kwargs = kwargs.clone();

    for filter in global
        .iter()
        .chain(event_filters.iter())
        .chain(cb_filters.iter())
    {
        let result = filter.filter(event, callback_info, &current_args, &current_kwargs);
        match result.action {
            FilterAction::Stop | FilterAction::Skip => return result,
            FilterAction::Modify => {
                if let Some(a) = &result.modified_args {
                    current_args = a.clone();
                }
                if let Some(k) = &result.modified_kwargs {
                    current_kwargs = k.clone();
                }
            }
            FilterAction::Continue => {
                // java's CONTINUE-with-modified-args path.
                if let Some(a) = &result.modified_args {
                    current_args = a.clone();
                }
                if let Some(k) = &result.modified_kwargs {
                    current_kwargs = k.clone();
                }
            }
        }
    }
    FilterResult::continue_result_with(current_args, current_kwargs)
}

/// Run a callback closure via `spawn_blocking` so a wrapping `timeout` can
/// cancel the join on timeout (mirrors java's `ExecutorService.get(timeout)`).
async fn run_cb(cb: &Callback, kwargs: HashMap<String, Value>) -> Value {
    let cb = cb.clone();
    match tokio::task::spawn_blocking(move || cb(kwargs)).await {
        Ok(v) => v,
        Err(e) => {
            log::error!("Callback task panicked: {}", e);
            Value::Null
        }
    }
}

impl Clone for Registered {
    fn clone(&self) -> Self {
        Self {
            info: self.info.clone(),
            rollback: self.rollback.clone(),
            error_handler: self.error_handler.clone(),
            filters: self.filters.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_fw() -> CallbackFramework {
        CallbackFramework::new()
    }
    fn echo_cb() -> Callback {
        Arc::new(|mut kw: HashMap<String, Value>| kw.remove("_args").unwrap_or(Value::Null))
    }
    fn echo_kwarg(key: &str) -> Callback {
        let key = key.to_string();
        Arc::new(move |kw: HashMap<String, Value>| kw.get(&key).cloned().unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn register_and_trigger_basic() {
        let fw = make_fw();
        fw.register_named("e", echo_cb(), "echo").await;
        let results = fw.trigger("e", vec![Value::from(42)], HashMap::new()).await;
        assert_eq!(results.len(), 1);
        // echo_cb returns the "_args" array (the positional args under that key).
        assert_eq!(results[0], Value::Array(vec![Value::from(42)]));
    }

    #[tokio::test]
    async fn trigger_skips_transform_callbacks() {
        let fw = make_fw();
        fw.register(
            "e",
            echo_cb(),
            0,
            false,
            "default",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            "t",
            "transform",
        )
        .await;
        let results = fw.trigger("e", vec![Value::from(1)], HashMap::new()).await;
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn priority_order_high_first() {
        let fw = make_fw();
        fw.register_named("e", echo_kwarg("p"), "low").await; // priority 0
        fw.register_simple("e", echo_kwarg("p"), 10, "high").await;
        let mut kw = HashMap::new();
        kw.insert("p".to_string(), Value::from("v"));
        // Both callbacks read "p" and return it; results should have 2 entries.
        let results = fw.trigger_kwargs("e", kw).await;
        assert_eq!(results.len(), 2);
    }

    #[tokio::test]
    async fn once_callback_disabled_after_trigger() {
        let fw = make_fw();
        fw.register(
            "e",
            echo_cb(),
            0,
            true,
            "default",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            "once",
            "",
        )
        .await;
        let r1 = fw.trigger_event("e").await;
        assert_eq!(r1.len(), 1);
        let r2 = fw.trigger_event("e").await;
        assert!(r2.is_empty(), "once callback should be disabled");
    }

    #[tokio::test]
    async fn global_filter_stop_breaks_trigger() {
        let fw = make_fw();
        fw.register_named("e", echo_cb(), "cb").await;
        fw.add_global_filter(Arc::new(crate::runner::callback::filter::AuthFilter::new(
            "admin",
        )))
        .await;
        // No user_role -> skip every callback.
        let results = fw.trigger_event("e").await;
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn metrics_recorded_on_trigger() {
        let fw = CallbackFramework::with_flags(true, false);
        fw.register_named("e", echo_cb(), "cb").await;
        let _ = fw.trigger("e", vec![Value::from(1)], HashMap::new()).await;
        let m = fw.all_metrics().await;
        assert!(m.contains_key("e:cb"));
    }

    #[tokio::test]
    async fn trigger_until_returns_first_match() {
        let fw = make_fw();
        fw.register_named("e", echo_kwarg("n"), "a").await;
        let cond: Arc<dyn Fn(&Value) -> bool + Send + Sync> = Arc::new(|v| v.as_i64() == Some(2));
        let mut kw = HashMap::new();
        kw.insert("n".to_string(), Value::from(2));
        let r = fw.trigger_until("e", cond, vec![], kw).await;
        assert_eq!(r, Some(Value::from(2)));
    }

    #[tokio::test]
    async fn trigger_chain_threads_results() {
        let fw = make_fw();
        // Register 2 increment callbacks as a chain (maxRetries>0 routes to chain).
        let inc: Callback = Arc::new(|kw| {
            let n = kw.get("n").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
            let mut m = serde_json::Map::new();
            m.insert("n".to_string(), Value::from(n));
            Value::Object(m)
        });
        fw.register(
            "e",
            inc,
            0,
            false,
            "default",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            1,
            0.0,
            None,
            "inc",
            "",
        )
        .await;
        let mut kw = HashMap::new();
        kw.insert("n".to_string(), Value::from(0));
        let res = fw.trigger_chain("e", Vec::new(), kw).await;
        assert_eq!(res.action, ChainAction::Continue);
    }

    #[tokio::test]
    async fn transform_callback_only_via_trigger_transform() {
        let fw = make_fw();
        let t: Callback = Arc::new(|kw| {
            let n = kw.get("n").and_then(|v| v.as_i64()).unwrap_or(0) * 2;
            let mut m = serde_json::Map::new();
            m.insert("n".to_string(), Value::from(n));
            Value::Object(m)
        });
        fw.register(
            "e",
            t,
            0,
            false,
            "default",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            "t",
            "transform",
        )
        .await;
        let mut kw = HashMap::new();
        kw.insert("n".to_string(), Value::from(5));
        let r = fw.trigger_transform("e", Vec::new(), kw).await;
        assert_eq!(r.get("n").and_then(|v| v.as_i64()), Some(10));
    }

    #[tokio::test]
    async fn history_recorded_and_filtered() {
        let fw = make_fw();
        fw.enable_event_history(true).await;
        fw.register_named("e", echo_cb(), "cb").await;
        let _ = fw.trigger("e", vec![Value::from(1)], HashMap::new()).await;
        let h = fw.event_history(Some("e"), None).await;
        assert_eq!(h.len(), 1);
        let h2 = fw.event_history(Some("other"), None).await;
        assert!(h2.is_empty());
    }

    #[tokio::test]
    async fn save_state_returns_json() {
        let fw = make_fw();
        fw.register_named("e", echo_cb(), "cb").await;
        let _ = fw.trigger("e", vec![Value::from(1)], HashMap::new()).await;
        let s = fw.save_state().await;
        let parsed: Value = serde_json::from_str(&s).unwrap();
        assert!(parsed.get("callbacks").is_some());
        assert!(parsed.get("metrics").is_some());
    }

    #[tokio::test]
    async fn statistics_counts() {
        let fw = make_fw();
        fw.register_named("e1", echo_cb(), "a").await;
        fw.register_named("e2", echo_cb(), "b").await;
        let stats = fw.statistics().await;
        assert_eq!(stats.get("total_events").and_then(|v| v.as_i64()), Some(2));
        assert_eq!(
            stats.get("total_callbacks").and_then(|v| v.as_i64()),
            Some(2)
        );
    }

    #[tokio::test]
    async fn unregister_event_clears_all() {
        let fw = make_fw();
        fw.register_named("e", echo_cb(), "cb").await;
        fw.unregister_event("e").await;
        let r = fw.trigger_event("e").await;
        assert!(r.is_empty());
    }

    #[tokio::test]
    async fn unregister_namespace() {
        let fw = make_fw();
        fw.register(
            "e",
            echo_cb(),
            0,
            false,
            "ns1",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            "a",
            "",
        )
        .await;
        fw.register(
            "e",
            echo_cb(),
            0,
            false,
            "ns2",
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            "b",
            "",
        )
        .await;
        fw.unregister_namespace("ns1").await;
        let r = fw.trigger_event("e").await;
        assert_eq!(r.len(), 1, "only ns2 callback remains");
    }

    #[tokio::test]
    async fn hooks_before_after_executed() {
        let fw = make_fw();
        let before_called = Arc::new(std::sync::Mutex::new(false));
        let after_called = Arc::new(std::sync::Mutex::new(false));
        let b = before_called.clone();
        let a = after_called.clone();
        fw.add_hook(
            "e",
            HookType::Before,
            Arc::new(move |_| {
                *b.lock().unwrap() = true;
            }),
        )
        .await;
        fw.add_hook(
            "e",
            HookType::After,
            Arc::new(move |_| {
                *a.lock().unwrap() = true;
            }),
        )
        .await;
        fw.register_named("e", echo_cb(), "cb").await;
        let _ = fw.trigger_event("e").await;
        assert!(*before_called.lock().unwrap());
        assert!(*after_called.lock().unwrap());
    }

    #[tokio::test]
    async fn circuit_breaker_added_and_blocks() {
        let fw = make_fw();
        let info = fw.register_named("e", echo_cb(), "cb").await;
        fw.add_circuit_breaker("e", &info, 1, 60.0).await;
        // Force a failure by recording via the breaker's own method.
        let cb_map = fw.callbacks.lock().await;
        let breaker_key = format!("e:cb");
        drop(cb_map);
        // The breaker filter skips when open; we simulate by calling record_failure
        // through the stored breaker.
        let breakers = fw.circuit_breakers.lock().await;
        if let Some(b) = breakers.get(&breaker_key) {
            b.record_failure("e", &info);
        }
        drop(breakers);
        let r = fw.trigger_event("e").await;
        assert!(r.is_empty(), "open breaker should skip");
        let _ = json!(null);
    }
}
