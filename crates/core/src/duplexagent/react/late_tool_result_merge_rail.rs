//! Late worker-result merge rail.
//!
//! A worker result that arrives after the placeholder scan closed its call is
//! normally published as a background completion (`U*`). If a newer foreground
//! turn is still running, it can still be merged into that turn: this rail runs
//! before every supervisor model call and replaces the synthetic in-flight
//! `T*/A*` pair with the real tool result. The turn then produces one answer
//! containing the real result instead of a "still in progress" placeholder.
//!
//! Entries that no model call consumes stay in the store; the turn registry
//! drains them when the foreground turn commits and publishes them as `U*`
//! (AUTO/BACKGROUND) or drops them (MERGE/DROP).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

use crate::context::context_engine::ContextEngine;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::InFlightDelegationKeys;
use crate::models::message::BaseMessage;
use crate::agent_base::rail::{AgentCallbackContext, AgentRail};

/// How a late result is merged into the successor's model context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LateResultMode {
    /// Replace a synthetic in-flight `T*`, insert after a dangling
    /// `A(tool_calls)`, or treat an existing real T as already present.
    #[default]
    ToolResult,
    /// The tool already returned an `accepted` / pending T (local async DA).
    /// Replace that T with the real result and drop the superseded turn's
    /// "task accepted" answer, so the successor sees one completed tool call.
    ReplaceAccepted,
}

/// One real tool result that arrived after its synthetic placeholder.
#[derive(Debug, Clone)]
pub struct LateToolResult {
    pub session_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub user_query: Option<String>,
    pub output: String,
    /// Turn that owned the worker (the superseded turn).
    pub source_turn_id: String,
    /// AUTO/BACKGROUND publish a `U*` if no model call merges this result;
    /// MERGE/DROP never background it.
    pub background_on_miss: bool,
    /// How to apply the result to the successor's message list.
    pub mode: LateResultMode,
    /// Append the real T at the current message tail (removing the synthetic
    /// in-flight closure pair) instead of inserting it back after the original
    /// `A(tool_calls)`. Used by the merge window so the history stays honest:
    /// T1 was committed after U2.
    pub append_at_tail: bool,
}

impl LateToolResult {
    /// Payload for the `U*` fallback.
    pub fn background_payload(&self) -> BackgroundDelegationCompletionPayload {
        let mut payload =
            BackgroundDelegationCompletionPayload::new(&self.call_id, &self.tool_name)
                .with_tool_result(json!({"output": self.output}))
                .with_result_type("answer")
                .with_had_placeholder(true);
        if let Some(query) = self
            .user_query
            .as_deref()
            .filter(|query| !query.trim().is_empty())
        {
            payload = payload.with_user_query(query);
        }
        payload
    }
}

static STORE: LazyLock<Mutex<HashMap<String, HashMap<String, LateToolResult>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Call ids whose real T was merged into a successor turn.
///
/// The superseded turn's answer may reach the shared history *after* the merge
/// (the force-finish commit) and sit right after the merged T. It was never
/// delivered to the user; leaving it in the transcript makes the model believe
/// the old request was already answered, so the merged answer only covers the
/// new query. The rail drops that adjacent answer on every later model call.
static MERGED_CALLS: LazyLock<Mutex<HashMap<String, HashMap<String, String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn remember_merged(session_id: &str, call_id: &str, tool_name: &str) {
    let mut merged = MERGED_CALLS
        .lock()
        .expect("merged call store poisoned");
    merged
        .entry(session_id.to_string())
        .or_default()
        .insert(call_id.to_string(), tool_name.to_string());
}

fn merged_calls_for(session_id: &str) -> Vec<(String, String)> {
    MERGED_CALLS
        .lock()
        .ok()
        .and_then(|merged| merged.get(session_id).cloned())
        .map(|calls| calls.into_iter().collect())
        .unwrap_or_default()
}

fn ensure_merged_closures(messages: &mut Vec<Value>, session_id: &str) -> bool {
    let mut changed = false;
    for (call_id, stored_tool_name) in merged_calls_for(session_id) {
        if let Some(index) = messages
            .iter()
            .position(|message| is_tool_message_for(message, &call_id))
        {
            let tool_name = if stored_tool_name.trim().is_empty() {
                tool_name_for_call(messages, &call_id)
                    .unwrap_or_else(|| "上一轮工具".to_string())
            } else {
                stored_tool_name
            };
            changed |= ensure_closure_after(messages, index, &tool_name);
        }
    }
    changed
}

fn tool_name_for_call(messages: &[Value], call_id: &str) -> Option<String> {
    messages.iter().rev().find_map(|message| {
        if message.get("role").and_then(Value::as_str) != Some("assistant") {
            return None;
        }
        message
            .get("tool_calls")
            .and_then(Value::as_array)?
            .iter()
            .find_map(|call| {
                if call.get("id").and_then(Value::as_str) != Some(call_id) {
                    return None;
                }
                // Provider-facing messages nest `name`/`arguments` under
                // `function`; the BaseMessage round-trip flattens them.
                call.get("function")
                    .and_then(|function| function.get("name"))
                    .and_then(Value::as_str)
                    .or_else(|| call.get("name").and_then(Value::as_str))
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_string)
            })
    })
}

/// Process-wide late-result store, keyed by session then call id.
pub struct LateToolResultStore;

impl LateToolResultStore {
    pub fn put(result: LateToolResult) {
        let mut store = STORE.lock().expect("late tool result store poisoned");
        store
            .entry(result.session_id.clone())
            .or_default()
            .insert(result.call_id.clone(), result);
    }

    /// Drain every pending result for a session (the rail re-inserts the ones
    /// it could not merge).
    pub fn take_for_merge(session_id: &str) -> Vec<LateToolResult> {
        let mut store = STORE.lock().expect("late tool result store poisoned");
        store
            .remove(session_id)
            .map(|by_call| by_call.into_values().collect())
            .unwrap_or_default()
    }

    /// Drain pending results at turn commit (the `U*` fallback path).
    pub fn take_all(session_id: &str) -> Vec<LateToolResult> {
        Self::take_for_merge(session_id)
    }

    pub fn clear_session(session_id: &str) {
        Self::clear_session_inner(session_id, None);
    }

    /// Session cleanup variant for stream teardown: a barge-in queues the real
    /// T for the *successor* turn, and the superseded turn's stream cleanup can
    /// run before that successor registers its own stream ref. Keep entries
    /// owned by a still-live turn; the last live turn's cleanup removes them.
    ///
    /// Callers must not hold the turn-registry lock (unlike [`clear_session`],
    /// which is also called from the registry sweep while that lock is held).
    pub fn clear_session_preserving_live(session_id: &str) {
        let live_turns =
            crate::runner::duplex_turns::DuplexTurnRegistry::global().live_turn_ids(session_id);
        Self::clear_session_inner(session_id, Some(&live_turns));
    }

    fn clear_session_inner(
        session_id: &str,
        live_turns: Option<&std::collections::HashSet<String>>,
    ) {
        let mut store = STORE.lock().expect("late tool result store poisoned");
        if let Some(live_turns) = live_turns {
            let mut remove_session = false;
            if let Some(by_call) = store.get_mut(session_id) {
                by_call.retain(|_, entry| live_turns.contains(&entry.source_turn_id));
                remove_session = by_call.is_empty();
            }
            if remove_session {
                store.remove(session_id);
            }
        } else {
            store.remove(session_id);
        }
        let mut merged = MERGED_CALLS.lock().expect("merged call store poisoned");
        merged.remove(session_id);
    }

    #[cfg(test)]
    pub fn pending(session_id: &str) -> usize {
        STORE
            .lock()
            .expect("late tool result store poisoned")
            .get(session_id)
            .map(|by_call| by_call.len())
            .unwrap_or(0)
    }
}

/// `before_model_call` rail that merges late real tool results into the
/// current model messages and the live transcript.
pub struct LateToolResultMergeRail {
    context_engine: Arc<AsyncMutex<ContextEngine>>,
}

impl LateToolResultMergeRail {
    pub fn new(context_engine: Arc<AsyncMutex<ContextEngine>>) -> Self {
        Self { context_engine }
    }

    async fn patch_engine(&self, session_id: &str, merged: &[LateToolResult]) {
        let mut engine = self.context_engine.lock().await;
        let Some(existing) = engine.get_context(session_id).cloned() else {
            return;
        };
        let Ok(Value::Array(mut values)) = serde_json::to_value(existing.get_messages()) else {
            return;
        };
        let mut changed = ensure_merged_closures(&mut values, session_id);
        for entry in merged {
            changed |= apply_late_result(&mut values, entry) == LateResultApply::Patched;
        }
        if !changed {
            return;
        }
        let Ok(updated) = serde_json::from_value::<Vec<BaseMessage>>(Value::Array(values)) else {
            return;
        };
        let mut context = existing;
        context.set_messages(updated);
        engine.update_context(session_id, context);
    }
}

#[async_trait]
impl AgentRail for LateToolResultMergeRail {
    fn priority(&self) -> i32 {
        // Run after the background-history / provider-sanitize rails (12) so
        // the synthetic pair is present in the final model messages.
        10
    }

    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        // 工具已完成后的下一次模型调用才关闭窗口，避免生成初版回答再补调模型。
        let mut pending_hint = String::new();
        if let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) {
            let turn_id = session
                .get_state("team.turnId")
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let iteration = ctx
                .extra
                .get("llm_iteration")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if iteration > 1 {
                let (returned, pending) =
                    super::merge_window::close_before_model(session.session_id(), &turn_id).await;
                for result in returned {
                    LateToolResultStore::put(LateToolResult {
                        session_id: session.session_id().to_string(),
                        call_id: result.call_id,
                        tool_name: result.tool_name,
                        output: result.output,
                        user_query: None,
                        source_turn_id: turn_id.clone(),
                        background_on_miss: true,
                        mode: LateResultMode::ToolResult,
                        append_at_tail: true,
                    });
                }
                if !pending.is_empty() {
                    pending_hint = format!(
                        "[合并播报] 以下调用仍在后台执行，请与本轮结果一起说明，禁止声称已完成：{}",
                        pending
                            .iter()
                            .map(|(id, name)| format!("{name}({id})"))
                            .collect::<Vec<_>>()
                            .join("、")
                    );
                }
            }
        }
        // The controller/streaming path may fire rails without an
        // `AgentSessionApi`; fall back to the live ModelContext's session id
        // (same base session key the engine/store use).
        let session_id = if let Some(session) = ctx
            .session
            .and_then(|session| session.as_agent_session_api())
        {
            Some(session.session_id().to_string())
        } else {
            ctx.context
                .and_then(|context| context.as_model_context())
                .map(|context| context.session_id().to_string())
        };
        let Some(session_id) = session_id else {
            log::info!("[LATE-MERGE] rail invoked without session");
            return;
        };
        let Some(Value::Array(messages)) = ctx.inputs.get("messages").cloned() else {
            log::info!("[LATE-MERGE] rail invoked without messages session={session_id}");
            return;
        };
        log::info!(
            "[LATE-MERGE] rail invoked session={} messages={} has_session={}",
            session_id,
            messages.len(),
            ctx.session.is_some()
        );
        let mut messages = messages;
        let mut patched = false;
        let mut closures = false;
        let mut merged: Vec<String> = Vec::new();

        // 0. Keep a closure A after every merged T: the superseded turn's
        //    undelivered answer is replaced, never left as a bare `T U` pair.
        closures |= ensure_merged_closures(&mut messages, &session_id);

        // 1. Reconcile dangling tool calls from the shared engine context.
        //
        // Any placeholder scan (the controller's routing handler on a new UA,
        // or the duplex supersede hook) may close a call with its real parked
        // T and commit it to the engine. The running loop's ModelContext is a
        // clone taken before that commit: it still holds the dangling
        // A(tool_calls) and no T. Copy the real T across before this model
        // call so the answer includes the real result instead of "still
        // running / check later".
        let dangling = dangling_call_ids(&messages);
        let mut reconciled: Vec<(String, String)> = Vec::new();
        if !dangling.is_empty() {
            let engine_messages = {
                let engine = self.context_engine.lock().await;
                engine
                    .get_context(&session_id)
                    .map(|context| context.get_messages().to_vec())
                    .unwrap_or_default()
            };
            for message in engine_messages {
                if message.role != "tool" || is_synthetic_base(&message) {
                    continue;
                }
                let Some(call_id) = message.tool_call_id.as_deref() else {
                    continue;
                };
                if !dangling.contains(call_id) {
                    continue;
                }
                let output = message.content_str();
                let tool_name = tool_name_for_call(&messages, call_id).unwrap_or_default();
                if apply_output(&mut messages, call_id, &output) == LateResultApply::Patched {
                    patched = true;
                    merged.push(call_id.to_string());
                    remember_merged(&session_id, call_id, &tool_name);
                    reconciled.push((call_id.to_string(), output));
                }
            }
        }

        // 2. Queued late results (post-scan worker parks / supersede hook).
        let pending = LateToolResultStore::take_for_merge(&session_id);
        let mut unmatched = Vec::new();
        let mut merged_entries = Vec::new();
        for entry in pending {
            match apply_late_result(&mut messages, &entry) {
                LateResultApply::Missing => unmatched.push(entry),
                LateResultApply::Patched => {
                    patched = true;
                    if !entry.append_at_tail {
                        remember_merged(&session_id, &entry.call_id, &entry.tool_name);
                    }
                    merged.push(entry.call_id.clone());
                    merged_entries.push(entry);
                }
                LateResultApply::AlreadyPresent => {
                    if !entry.append_at_tail {
                        remember_merged(&session_id, &entry.call_id, &entry.tool_name);
                    }
                    merged.push(entry.call_id.clone());
                    merged_entries.push(entry);
                }
            }
        }
        // Keep unmatched entries for the turn-commit `U*` fallback.
        for entry in unmatched {
            LateToolResultStore::put(entry);
        }
        if !patched && merged.is_empty() && !closures && pending_hint.is_empty() {
            return;
        }
        // Tell the model explicitly to fold the taken-over task's real result
        // into this answer. Tail-appended results carry their own T at the end
        // and do not need the system hint.
        let hint_entries: Vec<LateToolResult> = merged_entries
            .iter()
            .filter(|entry| !entry.append_at_tail)
            .cloned()
            .collect();
        let hint = (!hint_entries.is_empty()).then(|| merge_hint(&hint_entries));
        if let Some(hint) = &hint {
            messages.push(json!({"role": "system", "content": hint}));
        }

        if !pending_hint.is_empty() {
            messages.push(json!({"role": "system", "content": pending_hint}));
        }

        // Current model call.
        let mut inputs = ctx.inputs.clone();
        inputs["messages"] = Value::Array(messages.clone());
        crate::agent_base::rail_writeback::stash_inputs(inputs);
        // Live transcript: patch the *live* context (not the model-call view,
        // which may carry ephemeral rows) so subsequent calls and the
        // committed history see the real T, not the placeholder.
        if let Some(live) = ctx
            .context
            .and_then(|context| context.as_model_context())
            .and_then(|context| serde_json::to_value(context.get_messages()).ok())
        {
            if let Value::Array(mut live_messages) = live {
                let mut changed = ensure_merged_closures(&mut live_messages, &session_id);
                for (call_id, output) in &reconciled {
                    changed |= apply_output(&mut live_messages, call_id, output)
                        == LateResultApply::Patched;
                }
                for entry in &merged_entries {
                    changed |=
                        apply_late_result(&mut live_messages, entry) == LateResultApply::Patched;
                }
                // The merge hint is an ephemeral instruction for this model
                // call only; it must not be committed to the transcript.
                if changed {
                    crate::agent_base::rail_writeback::stash_context_messages(Value::Array(
                        live_messages,
                    ));
                }
            }
        }
        self.patch_engine(&session_id, &merged_entries).await;
        log::info!(
            "[LATE-MERGE] merged {} late tool result(s) session={} calls={:?}",
            merged.len(),
            session_id,
            merged
        );
    }
}

/// Outcome of applying one late result to a message list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateResultApply {
    /// The synthetic T was replaced, or a missing T was inserted after its
    /// dangling `A(tool_calls)`.
    Patched,
    /// The list already contains the real (non-synthetic) T for this call.
    AlreadyPresent,
    /// Neither a T nor its dangling `A(tool_calls)` was found.
    Missing,
}

/// Remove the synthetic in-flight `T*/A*` closure pair committed when the
/// successor arrived, then append the real T at the current tail. Used by the
/// merge window so the history stays honest: T1 was committed after U2.
fn apply_append_at_tail(
    messages: &mut Vec<Value>,
    call_id: &str,
    output: &str,
) -> LateResultApply {
    if let Some(index) = messages.iter().position(|message| {
        is_tool_message_for(message, call_id) && is_synthetic_in_flight(message)
    }) {
        messages.remove(index);
        let remove_closure = messages.get(index).is_some_and(|message| {
            message.get("role").and_then(Value::as_str) == Some("assistant")
                && is_in_flight_closure(message)
        });
        if remove_closure {
            messages.remove(index);
        }
    }
    // A previous model call may already have appended the real T at the tail.
    if messages
        .iter()
        .any(|message| is_tool_message_for(message, call_id) && !is_synthetic_in_flight(message))
    {
        return LateResultApply::AlreadyPresent;
    }
    messages.push(json!({
        "role": "tool",
        "tool_call_id": call_id,
        "content": output,
    }));
    LateResultApply::Patched
}

fn is_in_flight_closure(message: &Value) -> bool {
    if let Some(content) = message.get("content").and_then(Value::as_str) {
        if content.contains("已在后台执行") || content.contains("已接管") {
            return true;
        }
    }
    message
        .get("metadata")
        .and_then(Value::as_object)
        .and_then(|metadata| metadata.get("rail"))
        .and_then(Value::as_str)
        .is_some_and(|rail| rail == "in_flight_a")
}

/// Apply one late result to a model/transcript message list.
///
/// 1. A synthetic in-flight `T*/A*` pair is replaced by the real T and the
///    synthetic "still executing" A* is dropped.
/// 2. If a real T is already present, consume the entry without changing it.
/// 3. If only the dangling `A(tool_calls)` exists (the successor turn created
///    its context clone before the scan committed the real T), insert the tool
///    message right after it.
pub fn apply_late_result(messages: &mut Vec<Value>, entry: &LateToolResult) -> LateResultApply {
    if entry.append_at_tail {
        return apply_append_at_tail(messages, &entry.call_id, &entry.output);
    }
    match entry.mode {
        LateResultMode::ToolResult => apply_with_entry(
            messages,
            &entry.call_id,
            &entry.output,
            Some(&entry.tool_name),
            entry.user_query.as_deref(),
        ),
        LateResultMode::ReplaceAccepted => apply_replace_accepted(
            messages,
            &entry.call_id,
            &entry.output,
            Some(&entry.tool_name),
            entry.user_query.as_deref(),
        ),
    }
}

/// Replace the `accepted` / pending tool result a local async DA returned when
/// its tool call was dispatched. The old turn's assistant answer ("任务已受理")
/// is undelivered and is dropped so the successor's merged answer covers the
/// real result.
fn apply_replace_accepted(
    messages: &mut Vec<Value>,
    call_id: &str,
    output: &str,
    tool_name: Option<&str>,
    user_query: Option<&str>,
) -> LateResultApply {
    let repaired = tool_name
        .map(|name| repair_tool_call(messages, call_id, name, user_query))
        .unwrap_or(false);
    let Some(index) = messages
        .iter()
        .position(|message| is_tool_message_for(message, call_id))
    else {
        // No T at all: fall back to the dangling-call insertion path.
        return apply_with_entry(messages, call_id, output, tool_name, user_query);
    };
    let MessageReplace::Replaced = replace_tool_content(messages, index, output) else {
        return if repaired {
            LateResultApply::Patched
        } else {
            LateResultApply::AlreadyPresent
        };
    };
    ensure_closure_after(messages, index, tool_name.unwrap_or(""));
    LateResultApply::Patched
}

enum MessageReplace {
    Replaced,
    Kept,
}

/// Replace an accepted/pending T in place. Returns `Kept` when the T is a real
/// result (not a pending hand-off) so the caller can report `AlreadyPresent`.
fn replace_tool_content(
    messages: &mut Vec<Value>,
    index: usize,
    output: &str,
) -> MessageReplace {
    let message = &messages[index];
    let pending = is_synthetic_in_flight(message)
        || message
            .get("content")
            .map(is_pending_accepted_content)
            .unwrap_or(false);
    if !pending {
        return MessageReplace::Kept;
    }
    if let Some(Value::Object(object)) = messages.get_mut(index) {
        object.insert("content".to_string(), Value::String(output.to_string()));
        if let Some(Value::Object(metadata)) = object.get_mut("metadata") {
            metadata.remove(InFlightDelegationKeys::METADATA_SYNTHETIC);
            metadata.remove(InFlightDelegationKeys::METADATA_IN_FLIGHT);
            metadata.insert(
                InFlightDelegationKeys::METADATA_DELEGATION_STATUS.to_string(),
                Value::String("completed".to_string()),
            );
        }
    }
    MessageReplace::Replaced
}

/// Whether a tool result content is the accepted/pending hand-off shape
/// returned by an async local tool (`{"status":"accepted", ...}`).
pub fn is_pending_accepted_content(content: &Value) -> bool {
    match content {
        Value::String(text) => {
            let trimmed = text.trim();
            if !trimmed.starts_with('{') {
                return false;
            }
            serde_json::from_str::<Value>(trimmed)
                .map(|value| is_pending_accepted_content(&value))
                .unwrap_or(false)
        }
        Value::Object(map) => {
            if map.get("status").and_then(Value::as_str) == Some("accepted")
                || map.get("pending").and_then(Value::as_bool) == Some(true)
            {
                return true;
            }
            // The tool channel wraps the real result under `result`; recurse
            // into it (and `output` for provider-round-tripped rows).
            ["result", "output", "content"]
                .iter()
                .filter_map(|key| map.get(*key))
                .any(is_pending_accepted_content)
        }
        Value::Array(items) => items.iter().any(is_pending_accepted_content),
        _ => false,
    }
}

/// [`apply_late_result`] with an explicit call id / output (used to copy a
/// real T from the shared engine context into a stale loop clone).
pub fn apply_output(
    messages: &mut Vec<Value>,
    call_id: &str,
    output: &str,
) -> LateResultApply {
    apply_with_entry(messages, call_id, output, None, None)
}

fn apply_with_entry(
    messages: &mut Vec<Value>,
    call_id: &str,
    output: &str,
    tool_name: Option<&str>,
    user_query: Option<&str>,
) -> LateResultApply {
    // The phone-side UA commit can persist the assistant tool call before the
    // streamed name/arguments land, leaving `{"name":"","arguments":""}`. The
    // model then ignores the real T, so repair the skeleton first.
    let repaired = tool_name
        .map(|name| repair_tool_call(messages, call_id, name, user_query))
        .unwrap_or(false);
    if let Some(index) = messages.iter().position(|message| {
        is_tool_message_for(message, call_id) && is_synthetic_in_flight(message)
    }) {
        if let Some(Value::Object(object)) = messages.get_mut(index) {
            object.insert("content".to_string(), Value::String(output.to_string()));
            if let Some(Value::Object(metadata)) = object.get_mut("metadata") {
                metadata.remove(InFlightDelegationKeys::METADATA_SYNTHETIC);
                metadata.remove(InFlightDelegationKeys::METADATA_IN_FLIGHT);
                metadata.insert(
                    InFlightDelegationKeys::METADATA_DELEGATION_STATUS.to_string(),
                    Value::String("completed".to_string()),
                );
            }
        }
        // Keep the `UATAUATA` shape: the real T must still be followed by an
        // assistant message before the next user turn. The placeholder A* (or
        // the superseded turn's undelivered answer) becomes a deterministic
        // closure instead of being deleted.
        ensure_closure_after(messages, index, tool_name.unwrap_or(""));
        return LateResultApply::Patched;
    }
    if messages
        .iter()
        .any(|message| is_tool_message_for(message, call_id))
    {
        return if repaired {
            LateResultApply::Patched
        } else {
            LateResultApply::AlreadyPresent
        };
    }
    // Dangling A(tool_calls): the scan committed the real T to the engine, but
    // this loop's context clone was created before that. Insert the T after the
    // assistant message so the next model call sees it.
    let dangling = messages.iter().rposition(|message| {
        message.get("role").and_then(Value::as_str) == Some("assistant")
            && message
                .get("tool_calls")
                .and_then(Value::as_array)
                .map(|calls| {
                    calls
                        .iter()
                        .any(|call| call.get("id").and_then(Value::as_str) == Some(call_id))
                })
                .unwrap_or(false)
    });
    if let Some(index) = dangling {
        messages.insert(
            index + 1,
            json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": output,
            }),
        );
        ensure_closure_after(messages, index + 1, tool_name.unwrap_or(""));
        return LateResultApply::Patched;
    }
    // A barge that lands before the superseded round commits its tool call
    // leaves an empty assistant placeholder in the shared history (UA pair
    // committed, TA never). Reconstruct that call from the late result so the
    // real T has an owner.
    if let Some(name) = tool_name {
        let placeholder = messages.iter().rposition(|message| {
            let empty_content = message
                .get("content")
                .and_then(Value::as_str)
                .map(|content| content.trim().is_empty())
                .unwrap_or(true);
            let no_calls = message
                .get("tool_calls")
                .and_then(Value::as_array)
                .map(|calls| calls.is_empty())
                .unwrap_or(true);
            message.get("role").and_then(Value::as_str) == Some("assistant")
                && empty_content
                && no_calls
        });
        if let Some(index) = placeholder {
            let arguments = match user_query.filter(|query| !query.trim().is_empty()) {
                Some(query) => json!({ "query": query }),
                None => json!({}),
            };
            if let Some(Value::Object(object)) = messages.get_mut(index) {
                object.insert(
                    "tool_calls".to_string(),
                    json!([{
                        "id": call_id,
                        "type": "function",
                        "function": {"name": name, "arguments": arguments.to_string()},
                    }]),
                );
            }
            messages.insert(
                index + 1,
                json!({"role": "tool", "tool_call_id": call_id, "content": output}),
            );
            ensure_closure_after(messages, index + 1, tool_name.unwrap_or(""));
            return LateResultApply::Patched;
        }
    }
    LateResultApply::Missing
}

/// Fill an empty function name/arguments on the assistant call that owns
/// `call_id` (the UA commit may persist the skeleton before the streamed
/// name/arguments are known).
fn repair_tool_call(
    messages: &mut Vec<Value>,
    call_id: &str,
    tool_name: &str,
    user_query: Option<&str>,
) -> bool {
    let Some(index) = messages.iter().rposition(|message| {
        message.get("role").and_then(Value::as_str) == Some("assistant")
            && message
                .get("tool_calls")
                .and_then(Value::as_array)
                .map(|calls| {
                    calls
                        .iter()
                        .any(|call| call.get("id").and_then(Value::as_str) == Some(call_id))
                })
                .unwrap_or(false)
    }) else {
        return false;
    };
    let arguments = match user_query.filter(|query| !query.trim().is_empty()) {
        Some(query) => json!({ "query": query }).to_string(),
        None => "{}".to_string(),
    };
    let Some(Value::Object(object)) = messages.get_mut(index) else {
        return false;
    };
    let Some(Value::Array(calls)) = object.get_mut("tool_calls") else {
        return false;
    };
    let mut changed = false;
    for call in calls {
        if call.get("id").and_then(Value::as_str) != Some(call_id) {
            continue;
        }
        let Some(Value::Object(function)) = call.get_mut("function") else {
            continue;
        };
        let name_empty = function
            .get("name")
            .and_then(Value::as_str)
            .map(|name| name.is_empty())
            .unwrap_or(true);
        if name_empty {
            function.insert("name".to_string(), Value::String(tool_name.to_string()));
            changed = true;
        }
        let arguments_empty = function
            .get("arguments")
            .and_then(Value::as_str)
            .map(|arguments| arguments.trim().is_empty())
            .unwrap_or(true);
        if arguments_empty {
            function.insert(
                "arguments".to_string(),
                Value::String(arguments.clone()),
            );
            changed = true;
        }
    }
    changed
}

/// Explicit instruction for the successor's answer. A real T for a previous
/// (taken-over) user request is easy for the model to treat as stale history
/// and omit; the hint makes "one merged broadcast" the target behavior.
fn merge_hint(entries: &[LateToolResult]) -> String {
    let mut hint =
        String::from("[合并播报] 上一轮被用户接管/打断的任务已完成，真实结果如下：\n");
    for entry in entries {
        let output = entry.output.trim();
        if output.is_empty() {
            continue;
        }
        hint.push_str(&format!("- {}：{}\n", entry.tool_name, output));
    }
    hint.push_str("请在本次回答中一并告知用户，不要遗漏。");
    hint
}

/// Text of the synthetic closure that keeps every tool result followed by an
/// assistant message (`UATAUATA`).
const CLOSURE_PREFIX: &str = "（已接管）";

fn closure_text(tool_name: &str) -> String {
    let name = tool_name.trim();
    let name = if name.is_empty() { "上一轮工具" } else { name };
    format!("{CLOSURE_PREFIX}{name} 已执行完成。")
}

/// Ensure the tool result at `t_index` is followed by exactly one assistant
/// closure before the next user/system message.
///
/// The placeholder scan writes a synthetic `T*/A*` pair, so the protocol shape
/// is `U A(tool_calls) T A U`. A late real T must keep that trailing A: simply
/// deleting the synthetic A* leaves `T U`, which strict providers reject and
/// which is not `UATAUATA`. The superseded turn's own undelivered answer (if
/// it landed after the T) is not shown as-is; it is replaced by the closure so
/// the model does not treat the old request as already answered.
fn ensure_closure_after(messages: &mut Vec<Value>, t_index: usize, tool_name: &str) -> bool {
    // Parallel tool calls produce several contiguous `tool` messages; the
    // closure belongs after the last one.
    let mut end = t_index;
    while end + 1 < messages.len()
        && messages[end + 1].get("role").and_then(Value::as_str) == Some("tool")
    {
        end += 1;
    }
    let text = closure_text(tool_name);
    match messages.get(end + 1) {
        Some(next)
            if next.get("role").and_then(Value::as_str) == Some("assistant")
                && next
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .map(|calls| calls.is_empty())
                    .unwrap_or(true) =>
        {
            let current = next.get("content").and_then(Value::as_str).unwrap_or("");
            if current == text {
                return false;
            }
            if let Some(Value::Object(object)) = messages.get_mut(end + 1) {
                object.insert("content".to_string(), Value::String(text));
                if let Some(Value::Object(metadata)) = object.get_mut("metadata") {
                    metadata.remove(InFlightDelegationKeys::METADATA_SYNTHETIC);
                    metadata.remove(InFlightDelegationKeys::METADATA_IN_FLIGHT);
                }
            }
            strip_extra_answers(messages, end + 2);
            true
        }
        _ => {
            messages.insert(
                end + 1,
                json!({"role": "assistant", "content": text}),
            );
            strip_extra_answers(messages, end + 2);
            true
        }
    }
}

/// After a closure, drop the superseded turn's own undelivered answer so the
/// transcript has exactly one assistant `A` between the real `T` and the next
/// user message.
fn strip_extra_answers(messages: &mut Vec<Value>, from: usize) {
    let index = from;
    while index < messages.len() {
        let message = &messages[index];
        if message.get("role").and_then(Value::as_str) != Some("assistant") {
            return;
        }
        let has_tool_calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|calls| !calls.is_empty())
            .unwrap_or(false);
        if has_tool_calls {
            return;
        }
        messages.remove(index);
    }
}

fn is_tool_message_for(message: &Value, call_id: &str) -> bool {
    message.get("role").and_then(Value::as_str) == Some("tool")
        && message.get("tool_call_id").and_then(Value::as_str) == Some(call_id)
}

fn is_synthetic_in_flight(message: &Value) -> bool {
    if let Some(metadata) = message.get("metadata").and_then(Value::as_object) {
        let flag = |key: &str| metadata.get(key).and_then(Value::as_bool).unwrap_or(false);
        if flag(InFlightDelegationKeys::METADATA_SYNTHETIC)
            && flag(InFlightDelegationKeys::METADATA_IN_FLIGHT)
        {
            return true;
        }
    }
    // Provider-facing message lists may drop metadata; the placeholder
    // formatter's sentinel text is stable, so recognize that too.
    synthetic_sentinel(
        message.get("role").and_then(Value::as_str).unwrap_or(""),
        message.get("content").and_then(Value::as_str).unwrap_or(""),
    )
}

/// 仅等待中的工具占位消息可以由后台完成结果覆盖。
pub(in crate::duplexagent) fn is_pending_tool_result(message: &BaseMessage) -> bool {
    message.role == "tool"
        && (is_synthetic_base(message) || is_pending_accepted_content(&message.content))
}

fn is_synthetic_base(message: &BaseMessage) -> bool {
    if let Some(metadata) = message.metadata.as_ref().and_then(Value::as_object) {
        let flag = |key: &str| metadata.get(key).and_then(Value::as_bool).unwrap_or(false);
        if flag(InFlightDelegationKeys::METADATA_SYNTHETIC)
            && flag(InFlightDelegationKeys::METADATA_IN_FLIGHT)
        {
            return true;
        }
    }
    synthetic_sentinel(&message.role, &message.content_str())
}

fn synthetic_sentinel(role: &str, content: &str) -> bool {
    match role {
        "tool" => content.trim_start().starts_with("[synthetic/in_flight]"),
        "assistant" => {
            content.starts_with("已知 ") && content.ends_with("已在后台执行，我将先处理用户的新请求。")
        }
        _ => false,
    }
}

/// Assistant `tool_calls` ids that have no matching tool message yet.
fn dangling_call_ids(messages: &[Value]) -> HashSet<String> {
    let mut pending = HashSet::new();
    for message in messages {
        match message.get("role").and_then(Value::as_str) {
            Some("assistant") => {
                if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        if let Some(call_id) = call.get("id").and_then(Value::as_str) {
                            pending.insert(call_id.to_string());
                        }
                    }
                }
            }
            Some("tool") => {
                if let Some(call_id) = message.get("tool_call_id").and_then(Value::as_str) {
                    pending.remove(call_id);
                }
            }
            _ => {}
        }
    }
    pending
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(call_id: &str, output: &str) -> LateToolResult {
        LateToolResult {
            session_id: "s1".to_string(),
            call_id: call_id.to_string(),
            tool_name: "device_agent".to_string(),
            user_query: Some("check battery".to_string()),
            output: output.to_string(),
            source_turn_id: "turn_1".to_string(),
            background_on_miss: true,
            mode: LateResultMode::ToolResult,
            append_at_tail: false,
        }
    }

    #[test]
    fn patch_replaces_synthetic_t_and_keeps_a_closure() {
        let mut messages = vec![
            json!({
                "role": "tool",
                "tool_call_id": "c1",
                "content": "正在后台执行…",
                "metadata": {"synthetic": true, "in_flight": true, "delegation_status": "executing"},
            }),
            json!({
                "role": "assistant",
                "content": "任务正在后台执行",
                "metadata": {"synthetic": true, "in_flight": true},
            }),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c1", "100%")),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert_eq!(messages[0]["content"], "100%");
        assert_eq!(messages[0]["metadata"]["delegation_status"], "completed");
        assert!(messages[0]["metadata"].get("synthetic").is_none());
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[2]["role"], "user");

        // Idempotent: the real T is already present, so the entry is consumed
        // without touching the transcript.
        assert_eq!(
            apply_late_result(&mut messages, &entry("c1", "100%")),
            LateResultApply::AlreadyPresent
        );
    }

    #[test]
    fn patch_replaces_synthetic_pair_without_metadata() {
        // The provider-facing message list may have lost metadata; the
        // placeholder formatter's sentinel text still identifies the pair.
        let mut messages = vec![
            json!({
                "role": "tool",
                "tool_call_id": "c3",
                "content": "[synthetic/in_flight] device_agent（检查电池电量） 正在后台执行…",
            }),
            json!({
                "role": "assistant",
                "content": "已知 device_agent 已在后台执行，我将先处理用户的新请求。",
            }),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c3", "76%")),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert_eq!(messages[0]["content"], "76%");
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[2]["role"], "user");
    }

    #[test]
    fn apply_replaces_the_superseded_answer_with_a_closure_after_a_dangling_insert() {
        // The old turn's answer was committed after the tool call but was never
        // delivered (the turn was superseded). Keeping it makes the model
        // believe the old request is answered.
        let mut messages = vec![
            json!({"role": "user", "content": "check battery"}),
            json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "c4",
                    "type": "function",
                    "function": {"name": "device_agent", "arguments": "{}"},
                }],
            }),
            json!({"role": "assistant", "content": "当前设备电量为 76%。"}),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c4", "76%")),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 5, "{messages:?}");
        assert_eq!(messages[2]["role"], "tool");
        assert_eq!(messages[2]["tool_call_id"], "c4");
        assert_eq!(messages[3]["role"], "assistant");
        assert_eq!(messages[3]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[4]["role"], "user");
        assert!(
            !messages.iter().any(|message| message["content"]
                == json!("当前设备电量为 76%。")),
            "the undelivered old answer must be replaced: {messages:?}"
        );
    }

    #[test]
    fn apply_replaces_the_superseded_answer_with_a_closure_after_a_synthetic_replace() {
        let mut messages = vec![
            json!({
                "role": "tool",
                "tool_call_id": "c5",
                "content": "[synthetic/in_flight] device_agent（检查电池电量） 正在后台执行…",
            }),
            json!({
                "role": "assistant",
                "content": "已知 device_agent 已在后台执行，我将先处理用户的新请求。",
            }),
            json!({"role": "assistant", "content": "当前设备电量为 76%。"}),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c5", "76%")),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert_eq!(messages[0]["role"], "tool");
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[2]["role"], "user");
        assert!(
            !messages.iter().any(|message| message["content"]
                == json!("当前设备电量为 76%。")),
            "the undelivered old answer must be replaced: {messages:?}"
        );
    }

    #[test]
    fn apply_repairs_an_empty_tool_call_name() {
        // The phone UA commit persisted the call skeleton before the streamed
        // name/arguments arrived; the model ignores a tool result whose call
        // has no function name.
        let mut messages = vec![
            json!({"role": "user", "content": "check battery and set volume to 5"}),
            json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "c9",
                    "type": "function",
                    "function": {"name": "", "arguments": ""},
                }],
            }),
            json!({
                "role": "tool",
                "tool_call_id": "c9",
                "content": "{\"result_type\":\"answer\",\"output\":\"100%\"}",
            }),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c9", "100%")),
            LateResultApply::Patched
        );
        assert_eq!(
            messages[1]["tool_calls"][0]["function"]["name"],
            "device_agent"
        );
        assert!(messages[1]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap()
            .contains("check battery"));
    }

    #[test]
    fn apply_reconstructs_an_empty_assistant_placeholder() {
        // Barge landed before the superseded round committed its tool call: the
        // shared history holds `user + assistant("")`. The real T has no owner
        // until the placeholder is promoted back to the tool call.
        let mut messages = vec![
            json!({"role": "user", "content": "check battery and set volume to 5"}),
            json!({"role": "assistant", "content": ""}),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c6", "76%")),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 5, "{messages:?}");
        assert_eq!(messages[1]["tool_calls"][0]["id"], "c6");
        assert_eq!(
            messages[1]["tool_calls"][0]["function"]["name"],
            "device_agent"
        );
        assert_eq!(messages[2]["role"], "tool");
        assert_eq!(messages[2]["tool_call_id"], "c6");
        assert_eq!(messages[2]["content"], "76%");
        assert_eq!(messages[3]["role"], "assistant");
        assert_eq!(messages[3]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[4]["role"], "user");
    }

    #[test]
    fn apply_inserts_real_t_after_a_dangling_assistant_tool_call() {
        let mut messages = vec![
            json!({"role": "user", "content": "check battery"}),
            json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "c2",
                    "type": "function",
                    "function": {"name": "device_agent", "arguments": "{}"},
                }],
            }),
            json!({"role": "user", "content": "set AC to 24"}),
        ];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c2", "100%")),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 5, "{messages:?}");
        assert_eq!(messages[1]["tool_calls"][0]["id"], "c2");
        assert_eq!(messages[2]["role"], "tool");
        assert_eq!(messages[2]["tool_call_id"], "c2");
        assert_eq!(messages[2]["content"], "100%");
        assert_eq!(messages[3]["role"], "assistant");
        assert_eq!(messages[3]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[4]["role"], "user");
    }

    #[test]
    fn apply_reports_missing_when_the_call_is_absent() {
        let mut messages = vec![json!({"role": "user", "content": "x"})];
        assert_eq!(
            apply_late_result(&mut messages, &entry("c9", "y")),
            LateResultApply::Missing
        );
        assert_eq!(messages.len(), 1);
    }

    #[tokio::test]
    async fn rail_patches_model_messages_and_transcript() {
        let engine = Arc::new(AsyncMutex::new(ContextEngine::new(
            crate::context::context_engine_config::ContextEngineConfig::default(),
        )));
        let rail = LateToolResultMergeRail::new(engine);
        let session = crate::session::AgentSessionApi::with_id(Some(&format!(
            "rail-{}",
            uuid::Uuid::new_v4()
        )));
        let mut pending = entry("c1", "100%");
        pending.session_id = session.session_id().to_string();
        LateToolResultStore::put(pending);

        let message_values = json!([
            {"role": "tool", "tool_call_id": "c1", "content": "执行中",
             "metadata": {"synthetic": true, "in_flight": true}},
            {"role": "assistant", "content": "正在执行",
             "metadata": {"synthetic": true, "in_flight": true}},
            {"role": "user", "content": "next"}
        ]);
        let mut live = crate::context::model_context::ModelContext::new("rail-ctx", 10);
        live.set_messages(
            serde_json::from_value::<Vec<BaseMessage>>(message_values.clone())
                .expect("live messages"),
        );
        let mut ctx = AgentCallbackContext {
            inputs: json!({"messages": message_values}),
            session: Some(&session),
            context: Some(&live),
            ..AgentCallbackContext::default()
        };
        // The writeback slots are keyed by the LLM task scope (empty outside a
        // bound scope), so bind a unique one: parallel tests would otherwise
        // drain each other's writeback.
        let task_id = format!("rail-task-{}", uuid::Uuid::new_v4());
        let written = crate::common::llm_task_scope::bind_scope(Some(task_id), async {
            rail.before_model_call(&mut ctx).await;
            let written = crate::agent_base::rail_writeback::take_context_messages();
            // Drain the sibling inputs writeback so it cannot leak into another
            // test on this thread.
            let mut drain = AgentCallbackContext::default();
            crate::agent_base::rail_writeback::apply_pending_inputs(&mut drain);
            (written, drain.inputs)
        })
        .await;
        let (written, model_inputs) = written;
        let written = written.expect("writeback");
        let messages = written.as_array().expect("array");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0]["content"], "100%");
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], "（已接管）device_agent 已执行完成。");
        assert_eq!(messages[2]["role"], "user");
        assert!(
            !messages.iter().any(|message| message["role"] == json!("system")),
            "merge hint must stay ephemeral: {messages:?}"
        );
        let model_messages = model_inputs["messages"].as_array().expect("model messages");
        assert!(
            model_messages.iter().any(|message| {
                message["role"] == json!("system")
                    && message["content"]
                        .as_str()
                        .unwrap_or("")
                        .contains("100%")
            }),
            "merge hint must be present in the model-call view: {model_messages:?}"
        );
        assert_eq!(LateToolResultStore::pending(session.session_id()), 0);
    }

    #[tokio::test]
    async fn rail_reconciles_dangling_call_from_engine_context() {
        let session = crate::session::AgentSessionApi::with_id(Some(&format!(
            "rail-engine-{}",
            uuid::Uuid::new_v4()
        )));
        let mut engine = ContextEngine::new(
            crate::context::context_engine_config::ContextEngineConfig::default(),
        );
        let mut engine_context = engine.create_context(session.session_id());
        let engine_messages = json!([
            {"role": "user", "content": "check battery"},
            {"role": "assistant", "content": "", "tool_calls": [{
                "id": "c2", "type": "function",
                "function": {"name": "device_agent", "arguments": "{}"}
            }]},
            {"role": "tool", "tool_call_id": "c2", "content": "当前设备电量为 76%。"},
        ]);
        engine_context
            .add_messages(
                serde_json::from_value::<Vec<BaseMessage>>(engine_messages)
                    .expect("engine messages"),
            )
            .await;
        engine.update_context(session.session_id(), engine_context);

        let rail = LateToolResultMergeRail::new(Arc::new(AsyncMutex::new(engine)));
        let live_values = json!([
            {"role": "user", "content": "check battery"},
            {"role": "assistant", "content": "", "tool_calls": [{
                "id": "c2", "type": "function",
                "function": {"name": "device_agent", "arguments": "{}"}
            }]},
            {"role": "user", "content": "set AC to 24"},
        ]);
        let mut live = crate::context::model_context::ModelContext::new("rail-engine", 10);
        live.set_messages(
            serde_json::from_value::<Vec<BaseMessage>>(live_values.clone())
                .expect("live messages"),
        );
        let mut ctx = AgentCallbackContext {
            inputs: json!({"messages": live_values}),
            session: Some(&session),
            context: Some(&live),
            ..AgentCallbackContext::default()
        };
        let task_id = format!("rail-engine-task-{}", uuid::Uuid::new_v4());
        let written = crate::common::llm_task_scope::bind_scope(Some(task_id), async {
            rail.before_model_call(&mut ctx).await;
            let written = crate::agent_base::rail_writeback::take_context_messages();
            let mut drain = AgentCallbackContext::default();
            crate::agent_base::rail_writeback::apply_pending_inputs(&mut drain);
            written
        })
        .await;
        let written = written.expect("writeback");
        let messages = written.as_array().expect("array");
        assert!(
            messages.iter().any(|message| {
                message.get("role").and_then(Value::as_str) == Some("tool")
                    && message.get("tool_call_id").and_then(Value::as_str) == Some("c2")
                    && message.get("content").and_then(Value::as_str)
                        == Some("当前设备电量为 76%。")
            }),
            "engine real T must be inserted after the dangling A: {messages:?}"
        );
    }

    #[tokio::test]
    async fn rail_drops_an_answer_committed_after_the_merge() {
        let engine = Arc::new(AsyncMutex::new(ContextEngine::new(
            crate::context::context_engine_config::ContextEngineConfig::default(),
        )));
        let rail = LateToolResultMergeRail::new(engine);
        let session = crate::session::AgentSessionApi::with_id(Some(&format!(
            "rail-late-answer-{}",
            uuid::Uuid::new_v4()
        )));
        let mut pending = entry("c7", "76%");
        pending.session_id = session.session_id().to_string();
        LateToolResultStore::put(pending);

        let call = json!([{
            "id": "c7", "type": "function",
            "function": {"name": "device_agent", "arguments": "{}"},
        }]);
        let first = json!([
            {"role": "user", "content": "check battery"},
            {"role": "assistant", "content": "", "tool_calls": call},
            {"role": "user", "content": "set AC to 24"},
        ]);
        let task_id = format!("rail-late-task-{}", uuid::Uuid::new_v4());
        crate::common::llm_task_scope::bind_scope(Some(task_id), async {
            let mut live = crate::context::model_context::ModelContext::new("rail-late", 10);
            live.set_messages(
                serde_json::from_value::<Vec<BaseMessage>>(first.clone()).expect("live"),
            );
            let mut ctx = AgentCallbackContext {
                inputs: json!({"messages": first}),
                session: Some(&session),
                context: Some(&live),
                ..AgentCallbackContext::default()
            };
            rail.before_model_call(&mut ctx).await;
            let mut drain = AgentCallbackContext::default();
            crate::agent_base::rail_writeback::apply_pending_inputs(&mut drain);
            let _ = crate::agent_base::rail_writeback::take_context_messages();

            // Second model call: the superseded turn's force-finish committed
            // its answer right after the merged T.
            let second = json!([
                {"role": "user", "content": "check battery"},
                {"role": "assistant", "content": "", "tool_calls": call},
                {"role": "tool", "tool_call_id": "c7", "content": "76%"},
                {"role": "assistant", "content": "当前设备电量为 76%。"},
                {"role": "user", "content": "set AC to 24"},
                {"role": "assistant", "content": "", "tool_calls": [{
                    "id": "c8", "type": "function",
                    "function": {"name": "car_agent", "arguments": "{}"},
                }]},
                {"role": "tool", "tool_call_id": "c8", "content": "24"},
            ]);
            let mut live2 = crate::context::model_context::ModelContext::new("rail-late2", 10);
            live2.set_messages(
                serde_json::from_value::<Vec<BaseMessage>>(second.clone()).expect("live2"),
            );
            let mut ctx2 = AgentCallbackContext {
                inputs: json!({"messages": second}),
                session: Some(&session),
                context: Some(&live2),
                ..AgentCallbackContext::default()
            };
            rail.before_model_call(&mut ctx2).await;
            let written =
                crate::agent_base::rail_writeback::take_context_messages().expect("writeback");
            let messages = written.as_array().expect("array");
            assert!(
                !messages.iter().any(|message| {
                    message.get("role").and_then(Value::as_str) == Some("assistant")
                        && message.get("content").and_then(Value::as_str)
                            == Some("当前设备电量为 76%。")
                }),
                "undelivered answer must be replaced: {messages:?}"
            );
            assert!(
                messages.iter().any(|message| {
                    message.get("role").and_then(Value::as_str) == Some("assistant")
                        && message.get("content").and_then(Value::as_str)
                            == Some("（已接管）device_agent 已执行完成。")
                }),
                "the merged T must keep an assistant closure: {messages:?}"
            );
            let mut drain = AgentCallbackContext::default();
            crate::agent_base::rail_writeback::apply_pending_inputs(&mut drain);
        })
        .await;
        LateToolResultStore::clear_session(session.session_id());
    }

    #[test]
    fn replace_accepted_swaps_the_pending_t_and_keeps_a_closure() {
        let mut messages = vec![
            json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "c1",
                    "type": "function",
                    "function": {
                        "name": "carControlAgent",
                        "arguments": "{\"subtask\":\"把空调调到24度\"}"
                    }
                }],
            }),
            json!({
                "role": "tool",
                "tool_call_id": "c1",
                "content": "{\"name\":\"carControlAgent\",\"result\":{\"ok\":true,\"status\":\"accepted\",\"taskId\":\"lat_1\",\"callId\":\"c1\"}}",
            }),
            json!({"role": "assistant", "content": "车控任务已受理，正在后台执行"}),
        ];
        let late = LateToolResult {
            output: "空调温度已设置为24度。".to_string(),
            mode: LateResultMode::ReplaceAccepted,
            append_at_tail: false,
            ..entry("c1", "")
        };
        assert_eq!(apply_late_result(&mut messages, &late), LateResultApply::Patched);
        assert_eq!(
            messages[1].get("content").and_then(Value::as_str),
            Some("空调温度已设置为24度。")
        );
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert_eq!(
            messages[2].get("content").and_then(Value::as_str),
            Some("（已接管）device_agent 已执行完成。"),
            "the superseded 'accepted' answer becomes a closure"
        );
    }

    #[test]
    fn replace_accepted_keeps_a_real_result_t() {
        let mut messages = vec![json!({
            "role": "tool",
            "tool_call_id": "c1",
            "content": "空调温度已设置为24度。",
        })];
        let late = LateToolResult {
            output: "另一个结果".to_string(),
            mode: LateResultMode::ReplaceAccepted,
            append_at_tail: false,
            ..entry("c1", "")
        };
        assert_eq!(
            apply_late_result(&mut messages, &late),
            LateResultApply::AlreadyPresent
        );
        assert_eq!(
            messages[0].get("content").and_then(Value::as_str),
            Some("空调温度已设置为24度。")
        );
    }

    #[test]
    fn clear_session_preserving_live_keeps_entries_for_live_turns() {
        let session = format!("late-preserve-{}", uuid::Uuid::new_v4());
        let mut live_entry = entry("c1", "one");
        live_entry.session_id = session.clone();
        live_entry.source_turn_id = "turn-live".to_string();
        let mut dead_entry = entry("c2", "two");
        dead_entry.session_id = session.clone();
        dead_entry.source_turn_id = "turn-dead".to_string();
        LateToolResultStore::put(live_entry);
        LateToolResultStore::put(dead_entry);

        let live: std::collections::HashSet<String> =
            ["turn-live".to_string()].into_iter().collect();
        LateToolResultStore::clear_session_inner(&session, Some(&live));

        let pending = LateToolResultStore::take_all(&session);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].call_id, "c1");
    }

    #[test]
    fn store_drains_per_session() {
        let session = format!("late-store-{}", uuid::Uuid::new_v4());
        let mut first = entry("c1", "one");
        first.session_id = session.clone();
        let mut second = entry("c2", "two");
        second.session_id = session.clone();
        LateToolResultStore::put(first);
        LateToolResultStore::put(second);
        assert_eq!(LateToolResultStore::pending(&session), 2);
        let drained = LateToolResultStore::take_for_merge(&session);
        assert_eq!(drained.len(), 2);
        assert_eq!(LateToolResultStore::pending(&session), 0);
    }
    #[tokio::test]
    async fn window_closes_before_answer_with_real_and_pending_tools_in_same_input() {
        use crate::duplexagent::react::merge_window as window;
        let sid = format!("before-answer-{}", uuid::Uuid::new_v4());
        let session = crate::session::AgentSessionApi::with_id(Some(&sid));
        session.update_state(std::collections::HashMap::from([(
            "team.turnId".to_string(),
            json!("U2"),
        )]));
        let engine = Arc::new(AsyncMutex::new(ContextEngine::new(
            crate::context::context_engine_config::ContextEngineConfig::default(),
        )));
        let rail = LateToolResultMergeRail::new(engine);
        window::merge_window_record_supersede(
            &sid,
            "U2",
            [
                ("t11".into(), "tool11".into()),
                ("t12".into(), "tool12".into()),
            ],
            [],
        );
        window::set_timeout(&sid, 0);
        let mut ready = entry("t11", "real-t11");
        ready.session_id = sid.clone();
        assert!(window::queue_for_merge(ready));
        let messages = json!([
            {"role": "tool", "tool_call_id": "t11", "content": "执行中",
                "metadata": {"synthetic": true, "in_flight": true}},
            {"role": "tool", "tool_call_id": "t12", "content": "执行中",
                "metadata": {"synthetic": true, "in_flight": true}},
            {"role": "assistant", "content": "正在执行", "metadata": {"synthetic": true}},
            {"role": "user", "content": "U2"},
            {"role": "tool", "tool_call_id": "t21", "content": "real-t21"}
        ]);
        let mut ctx = AgentCallbackContext {
            inputs: json!({"messages": messages}),
            session: Some(&session),
            ..AgentCallbackContext::default()
        };
        crate::common::llm_task_scope::bind_scope(Some(sid.clone()), async {
            ctx.extra.insert("llm_iteration".into(), json!(1));
            rail.before_model_call(&mut ctx).await;
            assert_eq!(window::owner(&sid).as_deref(), Some("U2"));
            ctx.extra.insert("llm_iteration".into(), json!(2));
            rail.before_model_call(&mut ctx).await;
            crate::agent_base::rail_writeback::apply_pending_inputs(&mut ctx);
            let rows = ctx.inputs["messages"].as_array().unwrap();
            assert!(rows
                .iter()
                .any(|m| m["tool_call_id"] == "t11" && m["content"] == "real-t11"));
            assert!(rows
                .iter()
                .any(|m| m["tool_call_id"] == "t21" && m["content"] == "real-t21"));
            assert!(rows.iter().any(|m| m["role"] == "system"
                && m["content"].as_str().unwrap_or("").contains("tool12(t12)")));
            assert!(window::owner(&sid).is_none());
            let mut late = entry("t12", "too-late");
            late.session_id = sid.clone();
            assert!(!window::queue_for_merge(late), "closed call must go to U*");
            assert_eq!(LateToolResultStore::pending(&sid), 0);
            crate::agent_base::rail_writeback::take_context_messages();
        })
        .await;
        window::merge_window_clear_session(&sid);
        LateToolResultStore::clear_session(&sid);
    }
}

#[cfg(test)]
mod append_at_tail_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn append_at_tail_removes_the_synthetic_pair_and_appends_the_real_t() {
        let mut messages = vec![
            json!({"role":"user","content":"u1"}),
            json!({"role":"assistant","content":"","tool_calls":[{"id":"c1","type":"function","function":{"name":"carControl","arguments":"{}"}}]}),
            json!({"role":"tool","tool_call_id":"c1","content":"[synthetic/in_flight] carControl 正在后台执行…"}),
            json!({"role":"assistant","content":"已知 carControl 已在后台执行，我将先处理用户的新请求。"}),
            json!({"role":"user","content":"u2"}),
            json!({"role":"assistant","content":"","tool_calls":[{"id":"c2","type":"function","function":{"name":"deviceStatus","arguments":"{}"}}]}),
            json!({"role":"tool","tool_call_id":"c2","content":"{\"volume\":0}"}),
        ];
        let entry = LateToolResult {
            session_id: "s".to_string(),
            call_id: "c1".to_string(),
            tool_name: "carControl".to_string(),
            user_query: None,
            output: "{\"ok\":true}".to_string(),
            source_turn_id: "t1".to_string(),
            background_on_miss: false,
            mode: LateResultMode::ToolResult,
            append_at_tail: true,
        };
        assert_eq!(
            apply_late_result(&mut messages, &entry),
            LateResultApply::Patched
        );
        assert_eq!(messages.len(), 6);
        assert_eq!(messages[2]["role"], "user");
        assert_eq!(messages[2]["content"], "u2");
        let last = messages.last().expect("tail T");
        assert_eq!(last["role"], "tool");
        assert_eq!(last["tool_call_id"], "c1");
        assert_eq!(last["content"], "{\"ok\":true}");
        assert!(!messages.iter().any(|message| {
            message["content"]
                .as_str()
                .is_some_and(|content| content.contains("正在后台执行") || content.contains("已在后台执行"))
        }));
    }
}
