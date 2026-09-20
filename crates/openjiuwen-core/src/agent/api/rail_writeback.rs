//! Write-back channel for JNI / foreign rails that mutate a *copy* of
//! [`AgentCallbackContext`] and cannot reach the live Rust context.
//!
//! Pure-Java AbilityManager keeps one mutable `AgentCallbackContext` across
//! `afterToolCall` → `propagateForceFinish(toolCtx, parentCtx)`. The JNI rail
//! bridge builds a fresh Java ctx per dispatch; without this channel,
//! `requestForceFinish` / `SUPPRESS_TOOL_RESULT` / mutated `EventInputs`
//! (e.g. demo `AlignCockpitXmlToolCallsRail` rewriting `ModelCallInputs.response`)
//! are discarded and ReactLoop never sees them.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use super::rail::AgentCallbackContext;
/// Shared wire key, retained for compatibility with existing Java rails.
pub const SUPPRESS_TOOL_RESULT: &str = "_background_delegation_suppress_tool_result";

tokio::task_local! {
    static WRITEBACK_SCOPE: String;
}

/// Bind foreign rail writebacks to a task. Cleanup also runs on cancellation
/// or panic because the guard lives across the scoped await.
pub async fn bind_task_scope<R>(
    task_id: Option<String>,
    future: impl std::future::Future<Output = R>,
) -> R {
    let id = task_id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_default();
    let nested_same_scope = WRITEBACK_SCOPE
        .try_with(|active| active == &id)
        .unwrap_or(false);
    struct Cleanup(Option<String>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Some(id) = &self.0 {
                clear_scope(id);
            }
        }
    }
    // Cleanup uses the explicit id, so it can live outside the task-local
    // future. Avoid another async wrapper around the large durable runtime
    // future: its extra state can overflow the Windows debug main stack.
    let _cleanup = Cleanup((!id.is_empty() && !nested_same_scope).then(|| id.clone()));
    WRITEBACK_SCOPE.scope(id, future).await
}

#[derive(Debug, Clone, Default)]
pub struct RailWriteback {
    pub force_finish: Option<Value>,
    pub suppress_tool_result: bool,
    pub extra: HashMap<String, Value>,
    /// Present when a foreign rail mutated `ToolCallInputs.tool_result`.
    pub tool_result: Option<Value>,
    /// Present when a foreign rail mutated `ToolCallInputs.tool_msg`.
    pub tool_msg: Option<Value>,
    /// Full `EventInputs` JSON after the Java rail ran (ModelCallInputs /
    /// ToolCallInputs). Applied onto the live Rust `ctx.inputs` so in-place
    /// Java mutations (messages / response / tool fields) survive the JNI
    /// boundary. Prefer this over piecemeal tool_result/tool_msg when present.
    pub inputs: Option<Value>,
}

fn by_call() -> &'static Mutex<HashMap<(String, String), RailWriteback>> {
    static BY_CALL: OnceLock<Mutex<HashMap<(String, String), RailWriteback>>> = OnceLock::new();
    BY_CALL.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Scope key for the single-slot channels below.
///
/// These slots are a rendezvous between "JNI rail just returned" and "react
/// loop drains it", with no call id to key on (`afterModelCall` carries none).
/// A bare process-global slot is only safe while one React task runs at a
/// time — which is exactly what a barge breaks: the superseded host's
/// background-completion round and the new UA turn's round execute
/// concurrently in the same process, and whichever stashes last wins for
/// both. Observed as the 北大 round's `poi_search` receiving the background
/// round's `notify_sa_msg` result (and committing its call id).
///
/// `WRITEBACK_SCOPE` is a `task_local!`, so the react task id is visible on
/// both the stash side (JNI rails run synchronously inside the round) and the
/// drain side. Rounds outside a bound scope share the `""` bucket, which is
/// the previous single-slot behaviour.
fn scope_key() -> String {
    WRITEBACK_SCOPE.try_with(Clone::clone).unwrap_or_default()
}

fn parent_force_finish() -> &'static Mutex<HashMap<String, Value>> {
    static PARENT_FORCE_FINISH: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    PARENT_FORCE_FINISH.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Force-finish requested by a *model-call* rail (`beforeModelCall` /
/// `afterModelCall`), which carries no tool call id.
///
/// In-process Java rails mutate one shared `AgentCallbackContext`, so
/// `NaviPoiSelectionRail.afterModelCall → forceFinishInputRequired` is visible
/// to `ReactLoop` immediately. The JNI bridge hands each rail a fresh Java ctx
/// and drops it, and the only [`take_parent_force_finish`] drain sits on the
/// tool-execution path — so a model-call force-finish was silently discarded
/// and the round settled `answer` instead of `input_required` (navi POI 选点
/// never suspended; SA re-dispatched the same subtask on every turn).
///
/// Kept separate from [`parent_force_finish`] so draining it around the model
/// call cannot steal a tool rail's propagation from `ReactLoop::execute_tools`.
fn model_call_force_finish() -> &'static Mutex<HashMap<String, Value>> {
    static MODEL_CALL_FORCE_FINISH: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    MODEL_CALL_FORCE_FINISH.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Pending full-inputs writeback for the next rail in the current dispatch
/// (model / invoke / tool). Keyed by the react task (see [`scope_key`]), not
/// by call id — applied immediately after each JNI rail returns so later rails
/// see prior mutations (Java shared-mutable-ctx parity).
fn pending_inputs() -> &'static Mutex<HashMap<String, Value>> {
    static PENDING_INPUTS: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    PENDING_INPUTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Stash a full `EventInputs` JSON blob produced by a foreign rail.
pub fn stash_inputs(inputs: Value) {
    if inputs.is_null() {
        return;
    }
    if let Ok(mut map) = pending_inputs().lock() {
        map.insert(scope_key(), inputs);
    }
}

/// Pending transcript writeback from a JNI rail that wrote through
/// `ctx.getContext()` (Java `ModelContext.addMessages` / `setMessages`). Rust
/// owns the real `ModelContext` behind `&mut` and cannot lend it over JNI, so
/// the transcript crosses as a snapshot and comes back here; the react loop
/// drains it right after firing rails and applies it to the live context.
fn pending_context_messages() -> &'static Mutex<HashMap<String, Value>> {
    static PENDING_CONTEXT_MESSAGES: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    PENDING_CONTEXT_MESSAGES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Pending `ctx.extra` writeback for the current dispatch, keyed by the react
/// task (see [`scope_key`]) rather than by call id — applied right after each
/// JNI rail returns, exactly like [`pending_inputs`].
///
/// Java rails use `ctx.getExtra()` as per-invoke scratch state that must
/// survive across `afterModelCall` firings — e.g.
/// `DaCrossDaFirstRoundPlanRail` sets `_da_first_round_plan_emitted` so it
/// seals the round exactly once. In-process Java mutates one long-lived ctx,
/// but the JNI bridge rebuilds the Java ctx per dispatch and drops it, so
/// without this channel those keys vanish and the rail re-fires every round
/// (observed as a spurious trailing `【da_planned_tools】-` artifact on the
/// settle round).
fn pending_extra() -> &'static Mutex<HashMap<String, HashMap<String, Value>>> {
    static PENDING_EXTRA: OnceLock<Mutex<HashMap<String, HashMap<String, Value>>>> =
        OnceLock::new();
    PENDING_EXTRA.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Stash `ctx.extra` as a foreign rail left it. Merged (not replaced) onto the
/// live ctx so rust-owned keys (`model_call_id`, …) are never dropped by a
/// Java rail that simply did not carry them back.
pub fn stash_extra(extra: HashMap<String, Value>) {
    if extra.is_empty() {
        return;
    }
    if let Ok(mut map) = pending_extra().lock() {
        map.entry(scope_key()).or_default().extend(extra);
    }
}

/// Apply + clear any pending `ctx.extra` writeback onto the live Rust ctx.
pub fn apply_pending_extra(ctx: &mut AgentCallbackContext<'_>) {
    let Some(extra) = pending_extra()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(&scope_key()))
    else {
        return;
    };
    for (k, v) in extra {
        ctx.extra.insert(k, v);
    }
}

/// Stash a rail-mutated transcript (JSON array of messages).
pub fn stash_context_messages(messages: Value) {
    if !messages.is_array() {
        return;
    }
    if let Ok(mut map) = pending_context_messages().lock() {
        map.insert(scope_key(), messages);
    }
}

/// Drain the pending rail-mutated transcript, if any.
pub fn take_context_messages() -> Option<Value> {
    pending_context_messages().lock().ok()?.remove(&scope_key())
}

/// Apply + clear any pending full-inputs writeback onto the live Rust ctx.
/// Call after each rail/callback fire so priority-ordered rails observe each
/// other's mutations (demo Align at priority 5 → later AFTER_MODEL rails).
pub fn apply_pending_inputs(ctx: &mut AgentCallbackContext<'_>) {
    let Some(inputs) = pending_inputs()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(&scope_key()))
    else {
        return;
    };
    if !inputs.is_null() {
        ctx.inputs = inputs;
    }
}

/// Stash side-effects produced by a foreign rail for one tool call id.
pub fn stash_for_call(call_id: impl Into<String>, writeback: RailWriteback) {
    if let Some(inputs) = writeback.inputs.clone() {
        stash_inputs(inputs);
    }
    // `ctx.extra` is per-dispatch scratch, not per-tool-call: model-call rails
    // (`afterModelCall`) carry no call id at all. Route it through the pending
    // slot so both paths converge on the live ctx via `apply_pending_extra`.
    stash_extra(writeback.extra.clone());
    let call_id = call_id.into();
    if call_id.trim().is_empty() {
        // Still surface force-finish to the parent React ctx. A model-call rail
        // (`beforeModelCall` / `afterModelCall`) carries no call id at all, and
        // the tool-execution drain never runs for it — mirror it into the
        // model-call slot too so `railed_call_model` can pick it up.
        if let Some(ff) = writeback.force_finish.clone() {
            if let Ok(mut map) = parent_force_finish().lock() {
                map.insert(scope_key(), ff.clone());
            }
            if let Ok(mut map) = model_call_force_finish().lock() {
                map.insert(scope_key(), ff);
            }
        }
        return;
    }
    if let Ok(mut map) = by_call().lock() {
        let entry = map.entry((scope_key(), call_id)).or_default();
        if writeback.suppress_tool_result {
            entry.suppress_tool_result = true;
        }
        if writeback.force_finish.is_some() {
            entry.force_finish = writeback.force_finish.clone();
        }
        if writeback.tool_result.is_some() {
            entry.tool_result = writeback.tool_result.clone();
        }
        if writeback.tool_msg.is_some() {
            entry.tool_msg = writeback.tool_msg.clone();
        }
        if writeback.inputs.is_some() {
            entry.inputs = writeback.inputs.clone();
        }
        for (k, v) in writeback.extra {
            entry.extra.insert(k, v);
        }
    }
    if let Some(ff) = writeback.force_finish {
        if let Ok(mut map) = parent_force_finish().lock() {
            map.insert(scope_key(), ff);
        }
    }
}

/// Apply + clear writeback onto the per-tool Rust ctx (suppress / extra / force /
/// mutated tool_result + tool_msg on `ctx.inputs`).
pub fn apply_to_tool_ctx(call_id: &str, ctx: &mut AgentCallbackContext<'_>) {
    // Prefer full-inputs writeback already applied during rail dispatch; still
    // merge piecemeal fields for older writeback shapes.
    apply_pending_inputs(ctx);
    let Some(wb) = take_for_call(call_id) else {
        return;
    };
    if wb.suppress_tool_result {
        ctx.extra
            .insert(SUPPRESS_TOOL_RESULT.to_string(), Value::Bool(true));
    }
    for (k, v) in wb.extra {
        ctx.extra.insert(k, v);
    }
    if let Some(inputs) = wb.inputs {
        if !inputs.is_null() {
            ctx.inputs = inputs;
        }
    }
    if wb.tool_result.is_some() || wb.tool_msg.is_some() {
        if let Value::Object(ref mut map) = ctx.inputs {
            if let Some(tr) = wb.tool_result {
                map.insert("tool_result".to_string(), tr);
            }
            if let Some(tm) = wb.tool_msg {
                map.insert("tool_msg".to_string(), tm);
            }
        }
    }
    if let Some(ff) = wb.force_finish {
        ctx.request_force_finish(ff);
    }
}

fn take_for_call(call_id: &str) -> Option<RailWriteback> {
    if call_id.trim().is_empty() {
        return None;
    }
    by_call()
        .lock()
        .ok()?
        .remove(&(scope_key(), call_id.to_owned()))
}

/// Drain force-finish intended for the ReactLoop parent ctx (Java
/// `propagateForceFinish(toolCtx, parentCtx)`).
pub fn take_parent_force_finish() -> Option<Value> {
    parent_force_finish().lock().ok()?.remove(&scope_key())
}

/// Apply + clear a model-call rail's force-finish onto the live Rust ctx.
///
/// Call right after firing `BEFORE_MODEL_CALL` / `AFTER_MODEL_CALL` so
/// `ctx.has_force_finish_request()` / `try_consume_force_finish` see what the
/// Java rail requested (in-process Java shares one mutable ctx). See
/// [`model_call_force_finish`] for why this is a separate slot.
pub fn apply_model_call_force_finish(ctx: &mut AgentCallbackContext<'_>) {
    let Some(ff) = model_call_force_finish()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(&scope_key()))
    else {
        return;
    };
    // The same value was mirrored into `parent_force_finish`; drop it so the
    // tool-execution drain cannot replay this round's force-finish later.
    if let Ok(mut m) = parent_force_finish().lock() {
        m.remove(&scope_key());
    }
    ctx.request_force_finish(ff);
}

/// Drop every task-keyed slot for `task_id`. Called by
/// `bind_task_scope` when the scope unwinds, so a round
/// that force-finishes without draining its channels does not leak an entry.
pub fn clear_scope(task_id: &str) {
    if task_id.trim().is_empty() {
        return;
    }
    if let Ok(mut m) = by_call().lock() {
        m.retain(|(scope, _), _| scope != task_id);
    }
    if let Ok(mut m) = pending_inputs().lock() {
        m.remove(task_id);
    }
    if let Ok(mut m) = pending_extra().lock() {
        m.remove(task_id);
    }
    if let Ok(mut m) = pending_context_messages().lock() {
        m.remove(task_id);
    }
    if let Ok(mut m) = parent_force_finish().lock() {
        m.remove(task_id);
    }
    if let Ok(mut m) = model_call_force_finish().lock() {
        m.remove(task_id);
    }
}

/// Best-effort call id from a tool-call inputs JSON value.
pub fn call_id_from_inputs(inputs: &Value) -> String {
    inputs
        .get("tool_call")
        .and_then(|tc| tc.get("id"))
        .and_then(|v| v.as_str())
        .or_else(|| inputs.get("tool_call_id").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn identical_call_ids_in_concurrent_scopes_remain_isolated() {
        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let run = |scope: &'static str| {
            let barrier = barrier.clone();
            tokio::spawn(bind_task_scope(Some(scope.into()), async move {
                stash_for_call(
                    "same-call",
                    RailWriteback {
                        tool_result: Some(Value::from(scope)),
                        ..Default::default()
                    },
                );
                barrier.wait().await;
                let mut ctx = AgentCallbackContext::new();
                ctx.inputs = serde_json::json!({});
                apply_to_tool_ctx("same-call", &mut ctx);
                assert_eq!(ctx.inputs["tool_result"], scope);
            }))
        };
        let (left, right) = tokio::join!(run("left-call-scope"), run("right-call-scope"));
        left.unwrap();
        right.unwrap();
    }

    #[tokio::test]
    async fn cancellation_clears_pending_and_per_call_writebacks() {
        let (started, ready) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(bind_task_scope(Some("cancelled-rail".into()), async move {
            stash_inputs(serde_json::json!({"pending": true}));
            stash_for_call("unfinished", RailWriteback::default());
            started.send(()).unwrap();
            std::future::pending::<()>().await;
        }));
        ready.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(!pending_inputs()
            .lock()
            .unwrap()
            .contains_key("cancelled-rail"));
        assert!(!by_call()
            .lock()
            .unwrap()
            .keys()
            .any(|(scope, _)| scope == "cancelled-rail"));
    }

    #[tokio::test]
    async fn nested_same_scope_does_not_erase_parent_writeback() {
        bind_task_scope(Some("nested-rail".into()), async {
            stash_inputs(serde_json::json!({"parent": true}));
            bind_task_scope(Some("nested-rail".into()), async {}).await;
            let mut ctx = AgentCallbackContext::new();
            apply_pending_inputs(&mut ctx);
            assert_eq!(ctx.inputs["parent"], true);
        })
        .await;
    }

    #[tokio::test]
    async fn pending_inputs_writeback_replaces_ctx_inputs() {
        bind_task_scope(Some("test:pending_inputs_writeback_replaces_ctx_inputs".into()), async {
        let mut ctx = AgentCallbackContext::default();
        ctx.inputs = serde_json::json!({"messages": [], "response": null});
        stash_inputs(serde_json::json!({
            "messages": [],
            "response": {"role": "assistant", "content": "ok", "tool_calls": [{"id": "c1", "name": "navi-agent"}]}
        }));
        apply_pending_inputs(&mut ctx);
        assert_eq!(
            ctx.inputs
                .pointer("/response/tool_calls/0/name")
                .and_then(|v| v.as_str()),
            Some("navi-agent")
        );
        // Second apply is a no-op (channel cleared).
        let before = ctx.inputs.clone();
        apply_pending_inputs(&mut ctx);
        assert_eq!(ctx.inputs, before);
    }).await;
    }

    /// A Java rail's `ctx.getExtra()` mutations must survive the JNI ctx
    /// rebuild. `DaCrossDaFirstRoundPlanRail` seals its once-per-invoke emit
    /// with `_da_first_round_plan_emitted`; when that key is dropped the rail
    /// re-fires on the settle round and emits a spurious `【da_planned_tools】-`
    /// artifact the Java gold never produces.
    ///
    /// The pending slot is process-global (like every other channel here), so
    /// drain it first — a sibling test may have left a value behind.
    #[tokio::test]
    async fn pending_extra_writeback_merges_onto_ctx_and_preserves_rust_keys() {
        bind_task_scope(
            Some("test:pending_extra_writeback_merges_onto_ctx_and_preserves_rust_keys".into()),
            async {
                let mut ctx = AgentCallbackContext::default();
                apply_pending_extra(&mut ctx);
                ctx.extra.clear();
                ctx.extra
                    .insert("model_call_id".to_string(), Value::from("mc-1"));

                stash_extra(HashMap::from([(
                    "_da_first_round_plan_emitted".to_string(),
                    Value::Bool(true),
                )]));
                apply_pending_extra(&mut ctx);

                assert_eq!(
                    ctx.extra.get("_da_first_round_plan_emitted"),
                    Some(&Value::Bool(true)),
                    "rail seal must cross back"
                );
                assert_eq!(
                    ctx.extra.get("model_call_id"),
                    Some(&Value::from("mc-1")),
                    "merge must not drop rust-owned keys the Java side never carried"
                );

                // Drained: a second apply changes nothing.
                let before = ctx.extra.clone();
                apply_pending_extra(&mut ctx);
                assert_eq!(ctx.extra, before);
            },
        )
        .await;
    }

    /// Model-call rails (`afterModelCall`) have no tool call id, so the extra
    /// writeback must not be gated behind the per-call map.
    #[tokio::test]
    async fn stash_for_call_routes_extra_even_without_a_call_id() {
        bind_task_scope(
            Some("test:stash_for_call_routes_extra_even_without_a_call_id".into()),
            async {
                let mut ctx = AgentCallbackContext::default();
                apply_pending_extra(&mut ctx);
                ctx.extra.clear();
                stash_for_call(
                    "",
                    RailWriteback {
                        force_finish: None,
                        suppress_tool_result: false,
                        extra: HashMap::from([(
                            "stash_for_call_routes_extra_seen".to_string(),
                            Value::Bool(true),
                        )]),
                        tool_result: None,
                        tool_msg: None,
                        inputs: None,
                    },
                );
                apply_pending_extra(&mut ctx);
                assert_eq!(
                    ctx.extra.get("stash_for_call_routes_extra_seen"),
                    Some(&Value::Bool(true))
                );
            },
        )
        .await;
    }

    /// A model-call rail's `requestForceFinish` must reach the live Rust ctx.
    ///
    /// `NaviPoiSelectionRail.afterModelCall` calls
    /// `DemoNaviInputRequiredUtil.forceFinishInputRequired` when the model
    /// answered the POI 选点 round in plain text. It carries no tool call id, so
    /// before this drain existed the request landed only in the
    /// tool-propagation slot that `ReactLoop::execute_tools` reads — a round
    /// with no tool calls never got there. The round then settled `answer`
    /// instead of `input_required`, the A2A task never suspended, and SA
    /// re-dispatched the same navi subtask on every following turn
    /// (run202608082358: six `navi-agent` calls after 「第一个」).
    #[tokio::test]
    async fn model_call_force_finish_reaches_ctx_without_a_call_id() {
        use super as rrc;

        rrc::bind_task_scope(Some("task-navi-poi".to_string()), async {
            let mut ctx = AgentCallbackContext::default();
            stash_for_call(
                "",
                RailWriteback {
                    force_finish: Some(serde_json::json!({
                        "output": "为您找到多个地点，选择第几个呢？",
                        "result_type": "input_required",
                    })),
                    suppress_tool_result: false,
                    extra: HashMap::new(),
                    tool_result: None,
                    tool_msg: None,
                    inputs: None,
                },
            );

            apply_model_call_force_finish(&mut ctx);
            assert!(
                ctx.has_force_finish_request(),
                "afterModelCall force-finish must cross the JNI boundary"
            );
            let forced = ctx.consume_force_finish().expect("force finish result");
            assert_eq!(
                forced.result.get("result_type").and_then(|v| v.as_str()),
                Some("input_required")
            );

            // Mirrored into the tool slot at stash time, but cleared on drain so
            // `execute_tools` cannot replay this round's force-finish later.
            assert!(take_parent_force_finish().is_none());
        })
        .await;
    }

    /// A barge runs two React rounds concurrently in one process: the    /// superseded host's background-completion round and the new UA turn's
    /// round. With the writeback channels held in bare process-global slots,
    /// whichever rail stashed last won for *both* rounds — observed in
    /// run202608082301 as the 北大 round's `poi_search` receiving the
    /// background round's `notify_sa_msg` result and committing its call id.
    /// Keying by the react task id keeps them apart.
    #[tokio::test]
    async fn concurrent_rounds_do_not_share_pending_slots() {
        use super as rrc;

        let bg = rrc::bind_task_scope(Some("task-background".to_string()), async {
            stash_inputs(serde_json::json!({"tool_result": "notify_sa_msg: ok"}));
            stash_extra(HashMap::from([("who".to_string(), Value::from("bg"))]));
            stash_context_messages(serde_json::json!([{"role": "assistant", "content": "bg"}]));
            // The sibling round stashes in between — it must not clobber ours.
            rrc::bind_task_scope(Some("task-ua".to_string()), async {
                stash_inputs(serde_json::json!({"tool_result": "poi_search: 北京大学"}));
                stash_extra(HashMap::from([("who".to_string(), Value::from("ua"))]));
                stash_context_messages(serde_json::json!([{"role": "assistant", "content": "ua"}]));
                let mut ua_ctx = AgentCallbackContext::default();
                apply_pending_inputs(&mut ua_ctx);
                apply_pending_extra(&mut ua_ctx);
                (ua_ctx, take_context_messages())
            })
            .await;

            let mut bg_ctx = AgentCallbackContext::default();
            apply_pending_inputs(&mut bg_ctx);
            apply_pending_extra(&mut bg_ctx);
            (bg_ctx, take_context_messages())
        })
        .await;

        let (bg_ctx, bg_messages) = bg;
        assert_eq!(
            bg_ctx.inputs.get("tool_result").and_then(|v| v.as_str()),
            Some("notify_sa_msg: ok"),
            "background round must keep its own inputs"
        );
        assert_eq!(bg_ctx.extra.get("who"), Some(&Value::from("bg")));
        assert_eq!(
            bg_messages
                .as_ref()
                .and_then(|m| m.pointer("/0/content"))
                .and_then(|v| v.as_str()),
            Some("bg"),
        );
    }

    /// A round that force-finishes without draining must not leave its slots
    /// behind: `bind_task_scope` reaps them on unwind.
    #[tokio::test]
    async fn scope_exit_reaps_undrained_slots() {
        use super as rrc;

        rrc::bind_task_scope(Some("task-abandoned".to_string()), async {
            stash_inputs(serde_json::json!({"tool_result": "never drained"}));
            stash_extra(HashMap::from([("who".to_string(), Value::from("gone"))]));
        })
        .await;

        assert!(!pending_inputs()
            .lock()
            .unwrap()
            .contains_key("task-abandoned"));
        assert!(!pending_extra()
            .lock()
            .unwrap()
            .contains_key("task-abandoned"));
    }
    #[tokio::test]
    async fn cancelled_scope_reaps_undrained_writebacks() {
        use super as rrc;
        let result = tokio::time::timeout(
            std::time::Duration::from_millis(10),
            rrc::bind_task_scope(Some("task-cancelled-writeback".into()), async {
                stash_extra(HashMap::from([("left".into(), Value::Bool(true))]));
                std::future::pending::<()>().await;
            }),
        )
        .await;
        assert!(result.is_err());
        assert!(!pending_extra()
            .lock()
            .unwrap()
            .contains_key("task-cancelled-writeback"));
    }
    #[tokio::test]
    async fn identical_tool_call_ids_are_isolated_by_run_scope() {
        use super as rrc;
        rrc::bind_task_scope(Some("tool-owner-a".into()), async {
            stash_for_call(
                "same-call",
                RailWriteback {
                    tool_result: Some(Value::from("a")),
                    ..Default::default()
                },
            );
            rrc::bind_task_scope(Some("tool-owner-b".into()), async {
                stash_for_call(
                    "same-call",
                    RailWriteback {
                        tool_result: Some(Value::from("b")),
                        ..Default::default()
                    },
                );
                assert_eq!(
                    take_for_call("same-call").unwrap().tool_result,
                    Some(Value::from("b"))
                );
            })
            .await;
            assert_eq!(
                take_for_call("same-call").unwrap().tool_result,
                Some(Value::from("a"))
            );
        })
        .await;
    }
}
