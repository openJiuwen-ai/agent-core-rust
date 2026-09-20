//! Agent callback/rail registration and dispatch manager.
//!
//! Rust port of Java `com.openjiuwen.core.singleagent.AgentCallbackManager`.
//!
//! ## Java → Rust divergence
//!
//! Java's `AgentCallbackManager` registers both standalone
//! `Consumer<AgentCallbackContext>` callbacks and `AgentRail` instances into
//! the **process-global** `Runner.callbackFramework()` callback registry under
//! agent-id-prefixed event names, and `execute` re-dispatches through that
//! registry. Rust has no equivalent global callback registry in the sunk core,
//! so this manager dispatches **in-process**: rails and callbacks live in
//! `self` and `execute` fires them directly. The dispatch semantics (priority
//! ordering, higher-runs-first, registration-order ties) match Java; only the
//! storage/retrieval mechanism differs.
//!
//! ## Reflection → trait dispatch
//!
//! Java's `AgentCallbackManager.registerRail` calls `rail.getCallbacks()` — a
//! reflective scan that builds a `Map<Event, Consumer>` of only the hook
//! methods the subclass overrode — then registers each as a standalone
//! callback. Rust has no reflection; an `AgentRail` impl's overridden hook
//! methods ARE the callbacks (trait dispatch runs overridden bodies, skips
//! no-op defaults). So `register_rail` simply stores the rail; at fire time
//! [`fire_rail_event`] dispatches the event to the rail's matching method
//! (no-op if not overridden). No `EVENT_METHOD_MAP`, no `isBaseMethod`.
//!
//! ## init / uninit / tool registration
//!
//! Java's `registerRail(rail, agent)` calls `rail.init(agent)` and adds
//! `rail.getTools()` to `agent.getAbilityManager()`. Rust's manager does NOT
//! own the agent or its `AbilityManager` (it is a field OF the agent — a
//! self-reference would be unsound). So those side-effects live in the
//! `BaseAgent::register_rail` / `unregister_rail` impls: they call
//! `rail.init(self as &dyn AgentRef)`, add/remove tools on
//! `self.ability_manager_mut()`, then delegate storage to this manager. The
//! manager is pure storage + dispatch.
//!
//! ## Unregistration identity
//!
//! Java's `unregister(event, callback)` and `unregisterRail(rail, agent)` use
//! `Object.equals` (reference identity for the default `Object.equals`). Rust
//! has no built-in reference identity for `Arc<dyn Trait>` / `Box<dyn Trait>`,
//! so: callback unregistration matches via [`Arc::ptr_eq`] (two clones of the
//! same `Arc` share the data pointer); rail unregistration matches via the
//! raw data pointer of the stored `Box` vs. the passed `&dyn AgentRail`.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::single_agent::rail::{
    fire_rail_event, AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
};
use std::future::Future;
use std::pin::Pin;

/// Standalone callback bound to ONE event. Rust analogue of Java's
/// `Consumer<AgentCallbackContext>` registered via `registerCallback(event,
/// callback, priority)`.
///
/// Async because a callback may perform I/O (logging, steering, dispatching
/// back across a JNI boundary — see `JniCallbackRail`'s sister adapter).
/// Java's `Consumer.accept` is synchronous; the rust port is async to match
/// the rail subsystem (rails are async, and a callback and a rail fire from
/// the same `execute` loop).
#[async_trait]
pub trait AgentCallback: Send + Sync {
    /// Fire the callback for the bound event with the given context.
    async fn fire(&self, ctx: &AgentCallbackContext<'_>);

    /// Native Rust mutation hook. Existing foreign/observational callbacks keep
    /// their original implementation through this compatibility default.
    async fn fire_mut(&self, ctx: &mut AgentCallbackContext<'_>) {
        self.fire(ctx).await;
    }
}

/// A registered standalone callback: the callback object, the event it is
/// bound to, and its priority (higher runs first; ties broken by registration
/// order — Rust's stable sort preserves insertion order for equal keys).
struct RegisteredCallback {
    callback: Arc<dyn AgentCallback>,
    event: AgentCallbackEvent,
    priority: i32,
}

/// Manager for agent callback/rail registration and execution.
///
/// Rust port of Java `AgentCallbackManager`. Stores rails
/// (`Box<dyn AgentRail>`) and standalone callbacks (`Arc<dyn AgentCallback>`)
/// keyed per-event, and fires them in priority order from [`execute`].
/// Implements [`AgentCallbackFirer`] so an `AgentCallbackContext::fire(event,
/// Some(&manager))` dispatches through the manager (the same path Java's
/// `BaseAgent.fireCallbackEvent` → `AgentCallbackManager.execute` takes).
pub struct AgentCallbackManager {
    /// The agent id this manager belongs to (Java prefixes event names with
    /// it to avoid cross-agent collisions in the global registry; the rust
    /// in-process dispatch has no collisions, but the id is retained for
    /// diagnostics and API parity).
    #[allow(dead_code)]
    agent_id: String,
    /// Registered rails, in registration order. Each rail is fired for every
    /// event via [`fire_rail_event`]; unoverridden hooks are no-ops.
    rails: Vec<Box<dyn AgentRail>>,
    /// Registered standalone callbacks, in registration order.
    callbacks: Vec<RegisteredCallback>,
    /// Rails registered AFTER the host agent was wrapped in its process-global
    /// `Arc` (e.g. duplex `registerCallback` via JNI, which arrives at the
    /// thin shell after `new()`/`init()` wired the controller handlers). The
    /// duplex registry stores `Arc<DuplexReActAgent>` with no inner
    /// `Mutex`, so `register_rail(&mut self, ...)` (the trait entry) is served
    /// by `take` + `Arc::get_mut` + re-insert — but `init()` stashed a `Weak`
    /// back-ref into the controller's executor/handler (cycle break), and
    /// `Arc::get_mut` returns `None` while ANY `Weak` points at the `Arc`
    /// (regardless of `strong_count`). So late-registered rails can't reach
    /// `&mut self`. This inbox holds them under an internal `Mutex` reachable
    /// via `&self` ([`Self::register_rail_shared`]); [`Self::execute`] drains
    /// a snapshot (cheap `Arc` clones) before firing, so no lock is held across
    /// the awaited fire calls. The existing `rails`/`register_rail`/
    /// `unregister_rail` path (and its identity test) is untouched — only the
    /// duplex JNI late-registration path uses this. See
    /// `.plan-phase2d-spike-results.md` (core-rust-sink 2c-β-1).
    shared_rails: Mutex<Vec<Arc<dyn AgentRail>>>,
}

impl AgentCallbackManager {
    /// Construct a manager for the given agent id.
    pub fn new(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
            rails: Vec::new(),
            callbacks: Vec::new(),
            shared_rails: Mutex::new(Vec::new()),
        }
    }

    /// Register a rail. Storage only — the caller (`BaseAgent::register_rail`)
    /// is responsible for `rail.init(agent)` and adding `rail.tools()` to the
    /// agent's `AbilityManager`. Returns the registered rail as a `&dyn` for
    /// callers that need to call further methods on the just-registered rail.
    pub fn register_rail(&mut self, rail: Box<dyn AgentRail>) -> &dyn AgentRail {
        self.rails.push(rail);
        // Borrow the just-pushed rail and return a trait object reference. The
        // lifetime is tied to `&self` (the caller cannot outlive the manager).
        let rail_ref: &dyn AgentRail = self.rails.last().unwrap().as_ref();
        rail_ref
    }

    /// `&self` variant of [`register_rail`] for the duplex JNI late-registration
    /// path, where `&mut self` is unreachable (`Arc::get_mut` is blocked by the
    /// `init()`-stashed `Weak` back-ref — see [`Self::shared_rails`]). Wraps the
    /// `Box` as an `Arc` and pushes into the internal-`Mutex` inbox; [`execute`]
    /// drains a snapshot before firing. Does NOT return the `&dyn` reference
    /// (no caller needs it — the duplex `register_rail_shared` path ignores the
    /// return, unlike the trait `register_rail` identity-test path). Mirrors the
    /// storage-only contract of [`register_rail`]; the caller is responsible
    /// for `rail.init(agent)` + `rail.tools()` side-effects.
    pub async fn register_rail_shared(&self, rail: Box<dyn AgentRail>) -> usize {
        let mut shared = self.shared_rails.lock().await;
        let arc: Arc<dyn AgentRail> = Arc::from(rail);
        // `Arc::from(Box)` allocates a NEW Arc allocation (the refcount header
        // precedes the value), so the data pointer differs from the Box's. The
        // returned key is the stored Arc's data pointer - the only correct
        // identity to later [`Self::unregister_rail_shared_by_key`] against.
        let key = {
            let raw: &dyn AgentRail = arc.as_ref();
            raw as *const dyn AgentRail as *const () as usize
        };
        shared.push(arc);
        key
    }

    /// Unregister a late-registered rail by pointer identity - the `shared_rails`
    /// (duplex JNI late-registration) store's counterpart of `unregister_rail`.
    /// Needed for reconfigure idempotency: the auto-rail install path must drop
    /// the rails a previous configure installed before installing fresh ones
    /// (mirrors Java `autoDelegationRails` unregister-then-clear). Returns the
    /// removed rail, or `None` when the identity is not present.
    pub async fn unregister_rail_shared(&self, rail: &dyn AgentRail) -> Option<Arc<dyn AgentRail>> {
        let key = rail as *const dyn AgentRail as *const () as usize;
        self.unregister_rail_shared_by_key(key).await
    }

    /// [`Self::unregister_rail_shared`] by raw data-pointer key (the escape hatch
    /// for callers that must drop the `&self` borrow from registration before
    /// unregistering). The key is used purely for identity comparison.
    pub async fn unregister_rail_shared_by_key(&self, key: usize) -> Option<Arc<dyn AgentRail>> {
        let mut shared = self.shared_rails.lock().await;
        let pos = shared.iter().position(|r| {
            let stored: &dyn AgentRail = r.as_ref();
            (stored as *const dyn AgentRail as *const () as usize) == key
        })?;
        Some(shared.remove(pos))
    }

    /// Unregister a rail by pointer identity. Returns the removed rail (so
    /// the caller can `uninit` it and remove its tools from the
    /// `AbilityManager`) or `None` if not found. Mirrors Java's
    /// `unregisterRail(rail, agent)` — minus the agent/tool side-effects,
    /// which the `BaseAgent` impl performs on the returned `Box`.
    ///
    /// Identity is the rail's raw data pointer (the thin pointer, after
    /// stripping the trait vtable). Callers that registered via
    /// [`Self::register_rail`] can pass the returned `&dyn AgentRail` directly;
    /// callers that retained only a raw key (e.g. to dodge a borrow across a
    /// `&mut self` call) use [`Self::unregister_rail_by_key`].
    pub fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Option<Box<dyn AgentRail>> {
        let key = rail as *const dyn AgentRail as *const () as usize;
        self.unregister_rail_by_key(key)
    }

    /// Unregister a rail by its raw data-pointer key (the value obtained from
    /// `&dyn AgentRail as *const dyn AgentRail as *const () as usize`). This is
    /// the escape hatch for callers that must drop the `&self` borrow from
    /// [`Self::register_rail`] before calling `&mut self` to unregister (the
    /// borrow checker would otherwise reject holding the reference across the
    /// mutable call). The key is used purely for identity comparison; it is
    /// never dereferenced.
    pub fn unregister_rail_by_key(&mut self, key: usize) -> Option<Box<dyn AgentRail>> {
        let pos = self.rails.iter().position(|r| {
            let stored: &dyn AgentRail = r.as_ref();
            (stored as *const dyn AgentRail as *const () as usize) == key
        })?;
        Some(self.rails.remove(pos))
    }

    /// Register a standalone callback for an event with a priority (higher runs
    /// first). Mirrors Java's `registerCallback(event, callback, priority)`.
    /// The `Arc<dyn AgentCallback>` allows the caller to retain a clone for
    /// later [`Self::unregister_callback`] (identity match via `Arc::ptr_eq`).
    pub fn register_callback(
        &mut self,
        event: AgentCallbackEvent,
        callback: Arc<dyn AgentCallback>,
        priority: i32,
    ) {
        self.callbacks.push(RegisteredCallback {
            callback,
            event,
            priority,
        });
    }

    /// Register a standalone callback with the default priority (100).
    /// Mirrors Java's `registerCallback(event, callback)` overload.
    pub fn register_callback_default(
        &mut self,
        event: AgentCallbackEvent,
        callback: Arc<dyn AgentCallback>,
    ) {
        self.register_callback(event, callback, 100);
    }

    /// Unregister a standalone callback by `Arc` identity. Mirrors Java's
    /// `unregister(event, callback)`. Matches via [`Arc::ptr_eq`]: two clones
    /// of the same `Arc` share the data pointer and are treated as the same
    /// callback (the rust analogue of Java's reference-identity `Object.equals`).
    pub fn unregister_callback(
        &mut self,
        event: AgentCallbackEvent,
        callback: &Arc<dyn AgentCallback>,
    ) {
        self.callbacks
            .retain(|r| !(r.event == event && Arc::ptr_eq(&r.callback, callback)));
    }

    /// Clear hooks for a specific event, or all events when `event` is `None`.
    /// Mirrors Java's `clear(event)` / `clear(null)`.
    pub fn clear(&mut self, event: Option<AgentCallbackEvent>) {
        match event {
            Some(ev) => {
                self.callbacks.retain(|r| r.event != ev);
                // Rails fire for every event; clearing one event's hooks does
                // NOT remove the rails themselves (Java's `clear(event)` only
                // strips the matching `RailRegistration` entries, keeping the
                // rail registered for its other overridden hooks). Rust rails
                // dispatch per-method, so there is nothing to strip — a rail
                // overridden for `BeforeToolCall` and cleared for that event
                // would still no-op correctly only if removed entirely. We
                // match Java's "keep the rail, drop the per-event binding" by
                // leaving rails untouched (the no-op default makes an
                // unoverridden hook a no-op already; an overridden one cannot
                // be selectively silenced without removing the rail — a
                // documented divergence).
            }
            None => {
                self.callbacks.clear();
                self.rails.clear();
            }
        }
    }

    /// Whether any hooks are registered for an event. Mirrors Java's
    /// `hasHooks(event)`. Coarse for rails: a rail is "hooked" for an event
    /// if it overrides that event's method, but Rust cannot know that without
    // dispatching; instead, any registered rail counts as a hook for every
    /// event (the overridden body runs; unoverridden ones no-op). Standalone
    /// callbacks are checked per-event. This preserves the short-circuit
    /// optimization in `ReActAgent::fire_tool_event` (skip building a context
    // when there is nothing to fire).
    pub fn has_hooks(&self, event: AgentCallbackEvent) -> bool {
        !self.rails.is_empty() || self.callbacks.iter().any(|r| r.event == event)
    }

    /// Execute all hooks for an event in priority order (higher runs first;
    /// registration order breaks ties via Rust's stable sort). Mirrors Java's
    /// `execute(event, ctx)`.
    ///
    /// Builds a snapshot of (priority, fire-kind), sorts it, then fires each
    /// entry sequentially (Java's `Consumer.accept` loop is also sequential).
    /// Rail failures are swallowed by `fire_rail_event` (a rail returns `()`);
    /// standalone-callback failures are swallowed here (a callback must never
    /// break the dispatch loop — mirroring Java's `Consumer.accept` not
    /// propagating checked exceptions).
    pub async fn execute<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) where
        'a: 'b,
    {
        // Stamp the current event onto the ctx so rails that guard on
        // `ctx.event` (e.g. the JNI callback rail, which only dispatches back
        // into Java when `ctx.event == self.event`) match correctly. The
        // singleagent `ctx.fire` path sets this before delegating to the firer;
        // the duplex ReactLoop calls `fire_callback_event` directly (bypassing
        // `fire`), so without this stamp the ctx.event would be stale/None and
        // event-guarded rails would no-op. Idempotent for the `fire` path.
        ctx.set_event(event);

        // Collect a snapshot of entries to fire, tagged by kind. Each entry
        // carries its priority for the sort. Rails fire via `fire_rail_event`;
        // callbacks fire via `AgentCallback::fire`. The snapshot decouples the
        // sort/iteration from the (mutable) `ctx` borrow so the awaited fire
        // calls can reborrow `ctx` per iteration.
        //
        // Rails come from two stores: `self.rails` (construction-time, borrowed
        // `&'b`) and `self.shared_rails` (late-registered via
        // [`register_rail_shared`], held under a `Mutex`). The shared rails are
        // drained as owned `Arc` clones under a short lock (dropped before any
        // fire call) so no `Mutex` guard is held across an awaited fire.
        enum Entry<'r> {
            Rail(&'r dyn AgentRail, i32),
            RailShared(Arc<dyn AgentRail>, i32),
            Callback(&'r dyn AgentCallback, i32),
        }

        let mut entries: Vec<Entry<'_>> = Vec::new();
        for rail in &self.rails {
            entries.push(Entry::Rail(rail.as_ref(), rail.priority()));
        }
        // Drain a snapshot of the late-registered (shared) rails. Short lock:
        // cheap `Arc` clones out, guard dropped before the fire loop below.
        {
            let shared = self.shared_rails.lock().await;
            for rail in shared.iter() {
                entries.push(Entry::RailShared(Arc::clone(rail), rail.priority()));
            }
        }
        for r in &self.callbacks {
            if r.event == event {
                entries.push(Entry::Callback(r.callback.as_ref(), r.priority));
            }
        }

        // Sort by priority descending (higher runs first). Stable sort keeps
        // registration order for ties — matching Java's
        // `Integer.compare(right.priority(), left.priority())`.
        entries.sort_by_key(|e| match e {
            Entry::Rail(_, p) | Entry::RailShared(_, p) | Entry::Callback(_, p) => {
                std::cmp::Reverse(*p)
            }
        });

        for entry in entries {
            match entry {
                Entry::Rail(rail, _) => {
                    // fire_rail_event takes `&AgentCallbackContext`; `ctx` is
                    // `&mut`, reborrowed immutably here. JNI rails mutate a
                    // Java-side copy and stash writeback (force-finish /
                    // EventInputs); apply that onto the live Rust ctx before
                    // the next rail so priority order matches in-process Java
                    // (shared mutable ctx).
                    fire_rail_event(rail, event, ctx).await;
                    crate::single_agent::rail_writeback::apply_pending_inputs(ctx);
                    crate::single_agent::rail_writeback::apply_pending_extra(ctx);
                }
                Entry::RailShared(rail_arc, _) => {
                    fire_rail_event(rail_arc.as_ref(), event, ctx).await;
                    crate::single_agent::rail_writeback::apply_pending_inputs(ctx);
                    crate::single_agent::rail_writeback::apply_pending_extra(ctx);
                }
                Entry::Callback(cb, _) => {
                    cb.fire_mut(ctx).await;
                    crate::single_agent::rail_writeback::apply_pending_inputs(ctx);
                    crate::single_agent::rail_writeback::apply_pending_extra(ctx);
                }
            }
        }
    }
}

impl AgentCallbackFirer for AgentCallbackManager {
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(self.execute(event, ctx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::sync::Mutex;

    /// A rail that records every event it receives via its overridden hooks,
    /// and optionally appends its priority to `order` (for priority-sort tests).
    /// Overridden: before_tool_call, after_tool_call, on_tool_exception — the
    /// three tool-lifecycle hooks `fire_tool_event` fires. Other hooks stay
    /// no-op (the trait default), exercising the "overridden-only" semantics.
    struct RecordingRail {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        order: Option<Arc<Mutex<Vec<&'static str>>>>,
        label: &'static str,
        priority: i32,
    }

    impl RecordingRail {
        fn new(events: Arc<Mutex<Vec<AgentCallbackEvent>>>, priority: i32) -> Self {
            Self {
                events,
                order: None,
                label: "",
                priority,
            }
        }

        fn with_order(
            events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
            order: Arc<Mutex<Vec<&'static str>>>,
            label: &'static str,
            priority: i32,
        ) -> Self {
            Self {
                events,
                order: Some(order),
                label,
                priority,
            }
        }

        fn record(&self, event: AgentCallbackEvent) {
            self.events.lock().unwrap().push(event);
            if let Some(order) = &self.order {
                order.lock().unwrap().push(self.label);
            }
        }
    }

    #[async_trait]
    impl AgentRail for RecordingRail {
        fn priority(&self) -> i32 {
            self.priority
        }
        async fn before_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {
            self.record(AgentCallbackEvent::BeforeToolCall);
        }
        async fn after_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {
            self.record(AgentCallbackEvent::AfterToolCall);
        }
        async fn on_tool_exception(&self, _ctx: &AgentCallbackContext<'_>) {
            self.record(AgentCallbackEvent::OnToolException);
        }
    }

    /// A standalone callback bound to one event that records when it fires.
    struct RecordingCallback {
        event: AgentCallbackEvent,
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        order: Option<Arc<Mutex<Vec<&'static str>>>>,
        label: &'static str,
        #[allow(dead_code)]
        priority: i32,
    }

    impl RecordingCallback {
        fn new(
            event: AgentCallbackEvent,
            events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
            priority: i32,
        ) -> Self {
            Self {
                event,
                events,
                order: None,
                label: "",
                priority,
            }
        }

        fn with_order(
            event: AgentCallbackEvent,
            events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
            order: Arc<Mutex<Vec<&'static str>>>,
            label: &'static str,
            priority: i32,
        ) -> Self {
            Self {
                event,
                events,
                order: Some(order),
                label,
                priority,
            }
        }
    }

    #[async_trait]
    impl AgentCallback for RecordingCallback {
        async fn fire(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events.lock().unwrap().push(self.event);
            if let Some(order) = &self.order {
                order.lock().unwrap().push(self.label);
            }
        }
    }

    fn make_ctx(event: AgentCallbackEvent) -> AgentCallbackContext<'static> {
        let mut ctx = AgentCallbackContext::new();
        ctx.set_event(event);
        ctx
    }

    #[tokio::test]
    async fn execute_fires_rail_overridden_hook_only() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail::new(events.clone(), 50);
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_rail(Box::new(rail));

        // Fire an overridden event → recorded.
        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx)
            .await;
        // Fire a non-overridden event → no-op (not recorded).
        let mut ctx = make_ctx(AgentCallbackEvent::BeforeInvoke);
        mgr.execute(AgentCallbackEvent::BeforeInvoke, &mut ctx)
            .await;

        assert_eq!(
            events.lock().unwrap().as_slice(),
            &[AgentCallbackEvent::BeforeToolCall]
        );
    }

    #[tokio::test]
    async fn execute_fires_standalone_callback() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let cb = Arc::new(RecordingCallback::new(
            AgentCallbackEvent::AfterModelCall,
            events.clone(),
            100,
        ));
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_callback(AgentCallbackEvent::AfterModelCall, cb, 100);

        let mut ctx = make_ctx(AgentCallbackEvent::AfterModelCall);
        mgr.execute(AgentCallbackEvent::AfterModelCall, &mut ctx)
            .await;
        assert_eq!(
            events.lock().unwrap().as_slice(),
            &[AgentCallbackEvent::AfterModelCall]
        );
    }

    #[tokio::test]
    async fn execute_orders_by_priority_higher_first() {
        // Two rails: priority 100 and priority 10. Higher (100) must run first
        // (Java: Integer.compare(right.priority(), left.priority())).
        let events = Arc::new(Mutex::new(Vec::new()));
        let order = Arc::new(Mutex::new(Vec::new()));
        let rail_low = RecordingRail::with_order(events.clone(), order.clone(), "p10", 10);
        let rail_high = RecordingRail::with_order(events.clone(), order.clone(), "p100", 100);
        let mut mgr = AgentCallbackManager::new("agent-1");
        // Register low first to verify the sort (not registration order) wins.
        mgr.register_rail(Box::new(rail_low));
        mgr.register_rail(Box::new(rail_high));

        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx)
            .await;
        assert_eq!(
            events.lock().unwrap().as_slice(),
            &[
                AgentCallbackEvent::BeforeToolCall,
                AgentCallbackEvent::BeforeToolCall,
            ]
        );
        assert_eq!(order.lock().unwrap().as_slice(), &["p100", "p10"]);
    }

    #[tokio::test]
    async fn execute_mixes_rails_and_callbacks_in_priority_order() {
        // Rail priority 50, callback priority 10 → rail fires first (higher first).
        let rail_events = Arc::new(Mutex::new(Vec::new()));
        let cb_events = Arc::new(Mutex::new(Vec::new()));
        let order = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail::with_order(rail_events.clone(), order.clone(), "rail", 50);
        let cb = Arc::new(RecordingCallback::with_order(
            AgentCallbackEvent::BeforeToolCall,
            cb_events.clone(),
            order.clone(),
            "callback",
            10,
        ));
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_callback(AgentCallbackEvent::BeforeToolCall, cb, 10);
        mgr.register_rail(Box::new(rail));

        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx)
            .await;
        assert_eq!(cb_events.lock().unwrap().len(), 1);
        assert_eq!(rail_events.lock().unwrap().len(), 1);
        assert_eq!(order.lock().unwrap().as_slice(), &["rail", "callback"]);
    }

    #[tokio::test]
    async fn unregister_rail_by_identity_removes_it() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail::new(events.clone(), 50);
        let mut mgr = AgentCallbackManager::new("agent-1");
        // register_rail returns a `&dyn AgentRail` pointing at the stored Box's
        // allocation — the same data pointer unregister_rail compares against.
        // Capture that pointer as a raw `usize` so the `&self` borrow can end
        // before the `&mut self` unregister call (the borrow checker would
        // reject holding the reference across the mutable call).
        let rail_ref: &dyn AgentRail = mgr.register_rail(Box::new(rail));
        let rail_key = rail_ref as *const dyn AgentRail as *const () as usize;

        let removed = mgr.unregister_rail_by_key(rail_key);
        assert!(removed.is_some());
        // After removal, execute must not fire anything.
        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx)
            .await;
        assert!(events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unregister_rail_shared_by_key_removes_it() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mgr = AgentCallbackManager::new("agent-1");
        // register_rail_shared returns the stored `Arc`'s data pointer (the
        // `Arc::from(Box)` reallocation means the Box data pointer is NOT the
        // stored identity) - use that key to unregister.
        let rail: Box<dyn AgentRail> = Box::new(RecordingRail::new(events.clone(), 50));
        let key = mgr.register_rail_shared(rail).await;

        // Reconfigure semantics: unregister the previously installed rail.
        let removed = mgr.unregister_rail_shared_by_key(key).await;
        assert!(removed.is_some());
        // After removal, execute must not fire anything.
        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx)
            .await;
        assert!(events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unregister_rail_shared_missing_key_is_none() {
        let mgr = AgentCallbackManager::new("agent-1");
        let removed = mgr.unregister_rail_shared_by_key(0xDEAD_BEEF).await;
        assert!(removed.is_none());
    }

    #[tokio::test]
    async fn unregister_callback_by_arc_identity() {
        let events = Arc::new(Mutex::new(Vec::new()));
        // Declare as the trait-object type so Arc::clone yields
        // `Arc<dyn AgentCallback>` (matches register/unregister signatures).
        let cb: Arc<dyn AgentCallback> = Arc::new(RecordingCallback::new(
            AgentCallbackEvent::AfterModelCall,
            events.clone(),
            100,
        ));
        let mut mgr = AgentCallbackManager::new("agent-1");
        // Register with a clone of the Arc; keep `cb` for unregistration.
        mgr.register_callback(AgentCallbackEvent::AfterModelCall, Arc::clone(&cb), 100);

        let mut ctx = make_ctx(AgentCallbackEvent::AfterModelCall);
        mgr.execute(AgentCallbackEvent::AfterModelCall, &mut ctx)
            .await;
        assert_eq!(events.lock().unwrap().len(), 1);

        // Unregister using the original Arc (ptr_eq matches the clone).
        mgr.unregister_callback(AgentCallbackEvent::AfterModelCall, &cb);
        let mut ctx = make_ctx(AgentCallbackEvent::AfterModelCall);
        mgr.execute(AgentCallbackEvent::AfterModelCall, &mut ctx)
            .await;
        // No second fire after unregister.
        assert_eq!(events.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn clear_event_drops_standalone_callbacks_only() {
        let cb1 = Arc::new(RecordingCallback::new(
            AgentCallbackEvent::BeforeToolCall,
            Arc::new(Mutex::new(Vec::new())),
            100,
        ));
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_callback(AgentCallbackEvent::BeforeToolCall, cb1, 100);
        assert!(mgr.has_hooks(AgentCallbackEvent::BeforeToolCall));
        mgr.clear(Some(AgentCallbackEvent::BeforeToolCall));
        assert!(!mgr.has_hooks(AgentCallbackEvent::BeforeToolCall));
    }

    #[tokio::test]
    async fn clear_all_removes_rails_and_callbacks() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail::new(events.clone(), 50);
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_rail(Box::new(rail));
        mgr.register_callback(
            AgentCallbackEvent::BeforeToolCall,
            Arc::new(RecordingCallback::new(
                AgentCallbackEvent::BeforeToolCall,
                Arc::new(Mutex::new(Vec::new())),
                100,
            )),
            100,
        );
        assert!(mgr.has_hooks(AgentCallbackEvent::BeforeToolCall));
        mgr.clear(None);
        assert!(!mgr.has_hooks(AgentCallbackEvent::BeforeToolCall));
        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx)
            .await;
        assert!(events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn fire_callback_event_via_firer_dispatches_through_manager() {
        // The AgentCallbackFirer impl wires AgentCallbackContext::fire →
        // manager.execute. Verify the dispatch path end-to-end.
        let events = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail::new(events.clone(), 50);
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_rail(Box::new(rail));

        let mut ctx = make_ctx(AgentCallbackEvent::BeforeToolCall);
        // AgentCallbackContext::fire takes `Option<&dyn AgentCallbackFirer>`.
        ctx.fire(
            AgentCallbackEvent::BeforeToolCall,
            Some(&mgr as &dyn AgentCallbackFirer),
        )
        .await;
        assert_eq!(
            events.lock().unwrap().as_slice(),
            &[AgentCallbackEvent::BeforeToolCall]
        );
    }

    /// Standalone callbacks are `Send + Sync` (an `Arc<dyn AgentCallback>` is
    /// passable across tasks). Smoke-check the `Send` bound compiles.
    #[tokio::test]
    async fn callback_arc_is_send() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        struct Cb;
        #[async_trait]
        impl AgentCallback for Cb {
            async fn fire(&self, _ctx: &AgentCallbackContext<'_>) {
                COUNT.fetch_add(1, Ordering::SeqCst);
            }
        }
        let cb: Arc<dyn AgentCallback> = Arc::new(Cb);
        let mut mgr = AgentCallbackManager::new("agent-1");
        mgr.register_callback(AgentCallbackEvent::BeforeInvoke, Arc::clone(&cb), 10);
        let mut ctx = make_ctx(AgentCallbackEvent::BeforeInvoke);
        mgr.execute(AgentCallbackEvent::BeforeInvoke, &mut ctx)
            .await;
        assert_eq!(COUNT.load(Ordering::SeqCst), 1);
    }
}
