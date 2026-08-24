//! UA-atomicity wiring + state persistence helpers for [`DuplexController`].
//! Mirrors Java `com.openjiuwen.core.duplexagent.DuplexControllerUaSupport`.
//!
//! Java's static helpers reach into the controller via `ControllerAccess`
//! reflection (`config(this)` / `eventHandler(this)` / `taskManager(this)` /
//! `saveTaskManagerState(this, session)`); rust owns those fields directly, so
//! each helper takes the already-typed pieces it needs:
//! - `wire_ua_atomicity_to_routing_handler` takes `&DuplexController` (reads
//!   its stored event handler + downcasts to [`RoutingEventHandler`], mirroring
//!   `ControllerAccess.eventHandler(this) instanceof RoutingEventHandler`).
//! - `save_task_manager_state_with_ua_gate` / `restore_*` take
//!   `(&DuplexControllerConfig, &AsyncTaskManager, &SessionUaGate,
//!   &AgentSessionApi)` - the cleanup/stream paths hold `Arc` clones of these,
//!   so they thread the pieces rather than the whole controller.
//!
//! **Faithful deferrals** (dead in Java - not ported):
//! - The static `wireUaAtomicity(controller, reactLoop)` overload has **zero**
//!   callers (the instance method `DuplexController.wireUaAtomicity` inlines the
//!   same logic *and* assigns the `uaCommitListener` field); only the instance
//!   method is ported (on [`DuplexController::wire_ua_atomicity`]).
//! - The `resolveUaTurnSeq` / `stampUaTurnSeq` delegations and the deprecated
//!   `UA_TURN_SEQ_METADATA_KEY` re-export have zero external callers (rust call
//!   sites use [`ua_turn_seq_support`] directly); not ported.

use std::any::Any;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::controller::modules::task_manager::{AsyncTaskManager, TaskManagerState};
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::duplex_controller::DuplexController;
use crate::duplexagent::scheduler::routing_event_handler::RoutingEventHandler;
use crate::duplexagent::ua::ua_commit_helper::set_checkpoint_persist_enabled;
use crate::duplexagent::ua::SessionUaGate;
use crate::duplexagent::ua::UaCommitListener;
use crate::session::agent_session::AgentSessionApi;

/// Session-state key under which the [`SessionUaGate`] blob is persisted
/// alongside `task_manager_state` (mirrors Java `UA_GATE_STATE_KEY`).
pub const UA_GATE_STATE_KEY: &str = "ua_gate_state";

/// Persist shared-buffer CHECKPOINT-COMMIT into session state when parallel
/// same-session (or matcher parallel coordination) can race with
/// `createContext` reloads. Mirrors Java `wireCheckpointPersist`.
///
/// `UaCommitHelper.maybePersistCheckpoint` is a guarded no-op in rust (see
/// [`ua_commit_helper`] module docs), but the flag is kept for API parity so a
/// future native checkpoint path can gate on it.
pub fn wire_checkpoint_persist(config: Option<&DuplexControllerConfig>) {
    // UA atomicity alone also needs the shared buffer: rust ContextEngine
    // hands out clones, so barge placeholder can only see mid-loop UA with
    // tool_calls via persist/hydrate (Java getContext sees the live object).
    let enabled = config_support::is_parallel_session_queries_enabled(config)
        || config_support::is_parallel_coordination_enabled(config)
        || config_support::is_session_ua_atomicity_enabled(config);
    set_checkpoint_persist_enabled(enabled);
}

/// Push the session UA gate + UA commit listener onto the stored
/// [`RoutingEventHandler`] (if the controller's event handler is one). Mirrors
/// Java `wireUaAtomicityToRoutingHandler(controller, sessionUaGate, listener)`.
///
/// Java reads `ControllerAccess.eventHandler(controller)`; rust reads the
/// controller's `event_handler` field. The lock is released before awaiting the
/// routing handler's async setters (separate `RwLock`s - no deadlock).
pub async fn wire_ua_atomicity_to_routing_handler(
    controller: &DuplexController,
    session_ua_gate: &Arc<SessionUaGate>,
    listener: &Arc<dyn UaCommitListener>,
) {
    // `ControllerAccess.eventHandler(controller) instanceof RoutingEventHandler`.
    let handler_opt = controller.event_handler().lock().await.clone();
    let Some(handler) = handler_opt else {
        return;
    };
    // `&dyn EventHandler` upcasts to `&dyn Any` (EventHandler: Any), then
    // downcast to the concrete `RoutingEventHandler`.
    let any_ref: &dyn Any = &*handler;
    if let Some(routing) = any_ref.downcast_ref::<RoutingEventHandler>() {
        routing
            .set_session_ua_gate(Arc::clone(session_ua_gate))
            .await;
        routing.set_ua_commit_listener(Arc::clone(listener)).await;
    }
}

/// Restore the persisted [`SessionUaGate`] blob for a session (no-op when UA
/// atomicity is disabled or no gate state is saved). Mirrors Java
/// `restoreUaGateState(controller, session)`.
pub fn restore_ua_gate_state(
    config: &DuplexControllerConfig,
    session_ua_gate: &SessionUaGate,
    session: &AgentSessionApi,
) {
    if !config_support::is_session_ua_atomicity_enabled(Some(config)) {
        return;
    }
    let Some(controller_state) = session.get_state("controller") else {
        return;
    };
    let Some(state_map) = controller_state.as_object() else {
        return;
    };
    let Some(gate_state) = state_map.get(UA_GATE_STATE_KEY) else {
        return;
    };
    let Some(blob) = gate_state.as_object() else {
        return;
    };
    if blob.is_empty() {
        return;
    }
    session_ua_gate.load_state(session.session_id(), blob);
    log::info!(
        "Restored UA gate state for session {}",
        session.session_id()
    );
}

/// Persist the task-manager state (base `Controller.saveTaskManagerState`) and,
/// when UA atomicity + task persistence are both enabled, merge the
/// [`SessionUaGate`] blob under [`UA_GATE_STATE_KEY`] into the same
/// `controller` session-state key. Mirrors Java
/// `saveTaskManagerStateWithUaGate(controller, session)`.
///
/// Java's `ControllerAccess.saveTaskManagerState(controller, session)` is the
/// base `Controller.save_task_manager_state` (write
/// `{"controller":{"task_manager_state":state}}` when persistence is enabled);
/// [`DuplexController`] is a standalone struct (not a base `Controller`
/// subtype), so that base logic is inlined here.
pub async fn save_task_manager_state_with_ua_gate(
    config: &DuplexControllerConfig,
    task_manager: &AsyncTaskManager,
    session_ua_gate: &SessionUaGate,
    session: &AgentSessionApi,
) {
    // ControllerAccess.saveTaskManagerState(controller, session).
    if config.base.enable_task_persistence {
        let state = task_manager.get_state().await;
        let controller_state = serde_json::json!({ "task_manager_state": state });
        let mut map = std::collections::HashMap::new();
        map.insert("controller".to_string(), controller_state);
        session.update_state(map);
    }
    if !config_support::is_session_ua_atomicity_enabled(Some(config)) {
        return;
    }
    if !config.base.enable_task_persistence {
        return;
    }
    let gate_state = session_ua_gate.export_state(session.session_id());
    if gate_state.is_empty() {
        return;
    }
    let controller_state = session.get_state("controller");
    let mut merged: Map<String, Value> = Map::new();
    match controller_state.as_ref().and_then(|v| v.as_object()) {
        Some(existing) => {
            for (key, value) in existing {
                if !value.is_null() {
                    merged.insert(key.clone(), value.clone());
                }
            }
        }
        None => {
            // Java else branch: existing not a map -> re-fetch task-manager state.
            let state = task_manager.get_state().await;
            if let Ok(v) = serde_json::to_value(&state) {
                merged.insert("task_manager_state".to_string(), v);
            }
        }
    }
    merged.insert(UA_GATE_STATE_KEY.to_string(), Value::Object(gate_state));
    // Java: `session.updateState(Map.of("controller", null))` then
    // `session.updateState(Map.of("controller", merged))`. `update_state` is a
    // shallow merge, so the null write is immediately overwritten - ported for
    // parity (harmless).
    let mut clear = std::collections::HashMap::new();
    clear.insert("controller".to_string(), Value::Null);
    session.update_state(clear);
    let mut set = std::collections::HashMap::new();
    set.insert("controller".to_string(), Value::Object(merged));
    session.update_state(set);
}

/// Restore controller state (task manager + UA gate) without clearing sibling
/// tasks when no checkpoint exists. Mirrors Java
/// `restoreTaskManagerAndUaGate(controller, session)`.
///
/// Returns `true` when a `task_manager_state` was found and loaded. Java's
/// `session == null` guard is dead in rust (`&AgentSessionApi` is non-null).
pub async fn restore_task_manager_and_ua_gate(
    config: &DuplexControllerConfig,
    task_manager: &AsyncTaskManager,
    session_ua_gate: &SessionUaGate,
    session: &AgentSessionApi,
) -> bool {
    let Some(controller_state) = session.get_state("controller") else {
        log::info!(
            "No saved controller state for session {}, keeping TaskManager unchanged",
            session.session_id()
        );
        return false;
    };
    let Some(state_map) = controller_state.as_object() else {
        log::error!(
            "Failed to restore TaskManager state for session {}: controller state not a map, keeping TaskManager unchanged",
            session.session_id()
        );
        return false;
    };
    let Some(tm_state_value) = state_map.get("task_manager_state") else {
        log::info!(
            "No task_manager_state for session {}, keeping TaskManager unchanged",
            session.session_id()
        );
        return false;
    };
    log::info!(
        "Restoring TaskManager state for session {}",
        session.session_id()
    );
    // Java `TaskManagerState.fromMap((Map) tmState)` -> serde deserialize.
    let task_manager_state: TaskManagerState = match serde_json::from_value(tm_state_value.clone())
    {
        Ok(s) => s,
        Err(e) => {
            log::error!(
                "Failed to restore TaskManager state for session {}: {}, keeping TaskManager unchanged",
                session.session_id(),
                e
            );
            return false;
        }
    };
    let n_tasks = task_manager_state.tasks.len();
    let n_root = task_manager_state.root_tasks.len();
    task_manager.load_state(task_manager_state).await;
    restore_ua_gate_state(config, session_ua_gate, session);
    log::info!(
        "Successfully restored TaskManager state: {} tasks, {} root tasks",
        n_tasks,
        n_root
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::config::ControllerConfig;
    use crate::controller::task::{Task, TaskStatus};

    fn config_with(persist: bool, atomicity: bool) -> DuplexControllerConfig {
        let mut cfg = DuplexControllerConfig::new(ControllerConfig::default());
        cfg.base.enable_task_persistence = persist;
        cfg.set_enable_session_ua_atomicity(atomicity);
        cfg
    }

    fn session(id: &str) -> AgentSessionApi {
        AgentSessionApi::with_id(Some(id))
    }

    // ---- wire_checkpoint_persist ----

    #[test]
    fn wire_checkpoint_persist_sets_flag_on_parallel() {
        let was = crate::duplexagent::ua::is_checkpoint_persist_enabled();
        let mut cfg = DuplexControllerConfig::new(ControllerConfig::default());
        cfg.set_allow_parallel_session_queries(true);
        wire_checkpoint_persist(Some(&cfg));
        assert!(crate::duplexagent::ua::is_checkpoint_persist_enabled());
        let mut cfg2 = DuplexControllerConfig::new(ControllerConfig::default());
        cfg2.set_allow_parallel_session_queries(false);
        wire_checkpoint_persist(Some(&cfg2));
        assert!(!crate::duplexagent::ua::is_checkpoint_persist_enabled());
        wire_checkpoint_persist(None);
        assert!(!crate::duplexagent::ua::is_checkpoint_persist_enabled());
        // restore
        crate::duplexagent::ua::set_checkpoint_persist_enabled(was);
    }

    // ---- save / restore round-trip ----

    #[tokio::test]
    async fn save_persists_gate_state_when_atomicity_and_persistence_enabled() {
        let cfg = config_with(true, true);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        let gate = SessionUaGate::new();
        let sess = session("s1");
        // Register + advance the gate so export_state is non-empty.
        gate.register_turn("s1");
        gate.mark_first_a("s1", 0);

        save_task_manager_state_with_ua_gate(&cfg, &tm, &gate, &sess).await;

        let controller_state = sess
            .get_state("controller")
            .expect("controller state saved");
        let map = controller_state.as_object().expect("controller is a map");
        assert!(map.contains_key("task_manager_state"));
        assert!(map.contains_key(UA_GATE_STATE_KEY));
        let gate_blob = map.get(UA_GATE_STATE_KEY).unwrap().as_object().unwrap();
        assert_eq!(gate_blob["next_turn"], 1);
        assert_eq!(gate_blob["last_completed"], 0);
    }

    #[tokio::test]
    async fn save_skips_gate_state_when_atomicity_disabled() {
        let cfg = config_with(true, false);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        let gate = SessionUaGate::new();
        gate.register_turn("s1");
        let sess = session("s1");

        save_task_manager_state_with_ua_gate(&cfg, &tm, &gate, &sess).await;

        let controller_state = sess
            .get_state("controller")
            .expect("controller state saved");
        let map = controller_state.as_object().unwrap();
        assert!(map.contains_key("task_manager_state"));
        // UA gate state NOT merged when atomicity disabled.
        assert!(!map.contains_key(UA_GATE_STATE_KEY));
    }

    #[tokio::test]
    async fn save_skips_everything_when_persistence_disabled() {
        let cfg = config_with(false, true);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        let gate = SessionUaGate::new();
        gate.register_turn("s1");
        let sess = session("s1");

        save_task_manager_state_with_ua_gate(&cfg, &tm, &gate, &sess).await;

        // Nothing written when persistence disabled.
        assert!(sess.get_state("controller").is_none());
    }

    #[tokio::test]
    async fn save_skips_gate_state_when_gate_empty() {
        let cfg = config_with(true, true);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        let gate = SessionUaGate::new();
        // No turn registered -> export_state empty.
        let sess = session("s1");

        save_task_manager_state_with_ua_gate(&cfg, &tm, &gate, &sess).await;

        let controller_state = sess
            .get_state("controller")
            .expect("controller state saved");
        let map = controller_state.as_object().unwrap();
        assert!(map.contains_key("task_manager_state"));
        // Empty gate -> no ua_gate_state key merged.
        assert!(!map.contains_key(UA_GATE_STATE_KEY));
    }

    #[tokio::test]
    async fn restore_round_trips_task_manager_and_gate_state() {
        let cfg = config_with(true, true);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        // Seed a task into the manager.
        let mut task = Task::new("s1", "t1", "react");
        task.status = TaskStatus::Submitted;
        tm.add_task(task).await.unwrap();
        let gate = SessionUaGate::new();
        gate.register_turn("s1");
        gate.register_turn("s1");
        gate.mark_first_a("s1", 0);
        let sess = session("s1");

        save_task_manager_state_with_ua_gate(&cfg, &tm, &gate, &sess).await;

        // Fresh manager + gate restore from the persisted state.
        let tm2 = AsyncTaskManager::new(cfg.base.clone());
        let gate2 = SessionUaGate::new();
        let restored = restore_task_manager_and_ua_gate(&cfg, &tm2, &gate2, &sess).await;
        assert!(restored);
        assert_eq!(tm2.get_all_tasks().await.len(), 1);
        let blob = gate2.export_state("s1");
        assert_eq!(blob["next_turn"], 2);
        assert_eq!(blob["last_completed"], 0);
    }

    #[tokio::test]
    async fn restore_returns_false_when_no_controller_state() {
        let cfg = config_with(true, true);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        let gate = SessionUaGate::new();
        let sess = session("s1");
        let restored = restore_task_manager_and_ua_gate(&cfg, &tm, &gate, &sess).await;
        assert!(!restored);
    }

    #[tokio::test]
    async fn restore_returns_false_when_no_task_manager_state_key() {
        let cfg = config_with(true, true);
        let tm = AsyncTaskManager::new(cfg.base.clone());
        let gate = SessionUaGate::new();
        let sess = session("s1");
        // Write a controller map WITHOUT task_manager_state.
        let mut map = std::collections::HashMap::new();
        map.insert("controller".to_string(), serde_json::json!({"other": 1}));
        sess.update_state(map);

        let restored = restore_task_manager_and_ua_gate(&cfg, &tm, &gate, &sess).await;
        assert!(!restored);
    }

    // ---- restore_ua_gate_state ----

    #[test]
    fn restore_ua_gate_state_noop_when_atomicity_disabled() {
        let cfg = config_with(true, false);
        let gate = SessionUaGate::new();
        let sess = session("s1");
        // Pre-seed a gate blob in state - restore must NOT load it.
        let blob = {
            let g = SessionUaGate::new();
            g.register_turn("s1");
            g.mark_first_a("s1", 0);
            g.export_state("s1")
        };
        let mut map = std::collections::HashMap::new();
        map.insert(
            "controller".to_string(),
            serde_json::json!({ UA_GATE_STATE_KEY: blob }),
        );
        sess.update_state(map);

        restore_ua_gate_state(&cfg, &gate, &sess);
        // Gate untouched (no session state).
        assert!(gate.export_state("s1").is_empty());
    }

    #[test]
    fn restore_ua_gate_state_loads_when_atomicity_enabled() {
        let cfg = config_with(true, true);
        let gate = SessionUaGate::new();
        let sess = session("s1");
        let blob = {
            let g = SessionUaGate::new();
            g.register_turn("s1");
            g.mark_first_a("s1", 0);
            g.export_state("s1")
        };
        let mut map = std::collections::HashMap::new();
        map.insert(
            "controller".to_string(),
            serde_json::json!({ UA_GATE_STATE_KEY: blob }),
        );
        sess.update_state(map);

        restore_ua_gate_state(&cfg, &gate, &sess);
        let restored = gate.export_state("s1");
        assert_eq!(restored["next_turn"], 1);
        assert_eq!(restored["last_completed"], 0);
    }
}
