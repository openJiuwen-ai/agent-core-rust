//! Message stamper: stamps task-ref / UA-pair / background-completion /
//! progress-event metadata onto chat messages.
//!
//! Mirrors Java `MessageStamper` (static utility). Rust operates on
//! [`BaseMessage`] directly (the crate's unified message type used by the
//! context engine as `Vec<BaseMessage>`), rather than Java's polymorphic
//! `BaseMessage` subclass hierarchy - so the Java `instanceof`/`copyMessage`
//! chain collapses to `role` checks + `Clone`.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::foundation::llm::message::BaseMessage;

use super::message_metadata_keys::MessageMetadataKeys;
use super::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

fn progress_stage_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)stage=([a-z_]+)").unwrap())
}
fn progress_mcp_task_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)mcp_task_id=([^，,\s。]+)").unwrap())
}
fn progress_agent_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"远程委派进度通知：([^，,\s]+)").unwrap())
}

/// Stamp `event_id` onto a message if absent - mirrors Java `ensureEventId`.
/// No-op when `event_id` is blank or the message already carries a non-blank
/// one.
///
/// Reads the existing value the way Java does (`String.valueOf(existing)` then
/// `isBlank`): a non-string existing value (`42`, `true`, …) counts as
/// present, and a whitespace-only existing value counts as absent (so the new
/// id overwrites it) - both are spots where a plain `as_str` + `is_empty`
/// read would drift.
pub fn ensure_event_id(msg: &mut BaseMessage, event_id: &str) {
    if event_id.trim().is_empty() {
        return;
    }
    let exists = msg
        .metadata
        .as_ref()
        .and_then(|m| m.as_object())
        .and_then(|o| o.get(MessageMetadataKeys::METADATA_EVENT_ID))
        .map(any_value_text)
        .map_or(false, |s| !s.trim().is_empty());
    if exists {
        return;
    }
    let mut meta = metadata_map_owned(&msg.metadata);
    meta.insert(
        MessageMetadataKeys::METADATA_EVENT_ID.to_string(),
        Value::String(event_id.to_string()),
    );
    msg.metadata = some_or_none(meta);
}

/// `String.valueOf`-equivalent for a metadata value: strings pass through,
/// JSON null → `"null"`, anything else stringifies (serde) — mirrors the Java
/// existing-value probe in `ensureEventId`.
fn any_value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// Derive the progress event base `progress:{agent}:{stage}:{mcp}` from a
/// synthetic progress query, or `None` - mirrors Java `progressEventBase`.
pub fn progress_event_base(query: &str) -> Option<String> {
    if query.trim().is_empty() {
        return None;
    }
    // Mirrors Java `progressEventBase`: only genuine remote-delegation
    // progress queries (prefix-gated) derive a base — ordinary text that
    // happens to contain `stage=`/`mcp_task_id=` must not be forged into a
    // progress envelope and stamped with a progress event id. The regex find
    // itself is the field extraction (Java's CASE_INSENSITIVE patterns match
    // e.g. `STAGE=` — a case-sensitive substring pre-gate would drift).
    if !RemoteDelegationProgressPayload::is_remote_delegation_progress_query(query) {
        return None;
    }
    let stage = progress_stage_re().captures(query)?.get(1)?.as_str();
    if stage.trim().is_empty() {
        return None;
    }
    let mcp = progress_mcp_task_re().captures(query)?.get(1)?.as_str();
    if mcp.trim().is_empty() {
        return None;
    }
    let agent = progress_agent_re()
        .captures(query)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "remote".to_string());
    Some(format!("progress:{}:{}:{}", agent, stage, mcp))
}

/// Stamp progress event ids (`:U` / `:A` suffixes) onto a user/assistant pair
/// - mirrors Java `stampProgressEventIds`.
pub fn stamp_progress_event_ids(query: &str, user: &mut BaseMessage, assistant: &mut BaseMessage) {
    if let Some(base) = progress_event_base(query) {
        ensure_event_id(user, &format!("{}:U", base));
        ensure_event_id(assistant, &format!("{}:A", base));
    }
}

/// Stamp a user message with task-ref + UA-turn-seq metadata - mirrors Java
/// `stampUser`.
pub fn stamp_user(query: &str, task_id: &str, ua_turn_seq: i32) -> BaseMessage {
    let mut msg = base_message("user", Value::String(query.to_string()));
    apply_ua_pair_metadata(&mut msg, task_id, ua_turn_seq);
    msg
}

/// Mark a single message as a model-call ephemeral - mirrors Java
/// `markModelCallEphemeral(T)`.
pub fn mark_model_call_ephemeral(msg: &mut BaseMessage) {
    let mut meta = metadata_map_owned(&msg.metadata);
    meta.insert(
        MessageMetadataKeys::MODEL_CALL_EPHEMERAL_KEY.to_string(),
        Value::Bool(true),
    );
    msg.metadata = some_or_none(meta);
}

/// Mark each non-system message in a list as model-call ephemeral - mirrors
/// Java `markModelCallEphemeral(List)`. System messages pass through
/// unchanged.
pub fn mark_model_call_ephemeral_list(msgs: &[BaseMessage]) -> Vec<BaseMessage> {
    msgs.iter()
        .map(|m| {
            if m.role == "system" {
                m.clone()
            } else {
                let mut c = m.clone();
                mark_model_call_ephemeral(&mut c);
                c
            }
        })
        .collect()
}

/// Stamp a user message for a background-completion round - mirrors Java
/// `stampBackgroundCompletionUser`.
pub fn stamp_background_completion_user(query: &str, task_id: &str) -> BaseMessage {
    let mut msg = stamp_user(query, task_id, -1);
    let mut meta = metadata_map_owned(&msg.metadata);
    meta.insert(
        MessageMetadataKeys::METADATA_BACKGROUND_COMPLETION.to_string(),
        Value::Bool(true),
    );
    msg.metadata = some_or_none(meta);
    if let Some(base) = progress_event_base(query) {
        ensure_event_id(&mut msg, &format!("{}:U", base));
    }
    msg
}

/// Stamp an assistant message for a background-completion round - mirrors
/// Java `stampBackgroundCompletionAssistant`.
pub fn stamp_background_completion_assistant(
    assistant: &BaseMessage,
    task_id: &str,
) -> BaseMessage {
    let mut msg = stamp_assistant(assistant, task_id, -1);
    let mut meta = metadata_map_owned(&msg.metadata);
    meta.insert(
        MessageMetadataKeys::METADATA_BACKGROUND_COMPLETION.to_string(),
        Value::Bool(true),
    );
    msg.metadata = some_or_none(meta);
    msg
}

/// Stamp a list for a background-completion round - mirrors Java
/// `stampBackgroundCompletion`. Non-system messages get the
/// background-completion flag in addition to the task stamp.
pub fn stamp_background_completion_list(
    msgs: &[BaseMessage],
    task_id: &str,
    round: i32,
) -> Vec<BaseMessage> {
    let mut out = stamp_list(msgs, task_id, round);
    for m in &mut out {
        if m.role != "system" {
            let mut meta = metadata_map_owned(&m.metadata);
            meta.insert(
                MessageMetadataKeys::METADATA_BACKGROUND_COMPLETION.to_string(),
                Value::Bool(true),
            );
            m.metadata = some_or_none(meta);
        }
    }
    out
}

/// Stamp an assistant message with task-ref + UA-turn-seq metadata - mirrors
/// Java `stampAssistant`.
pub fn stamp_assistant(assistant: &BaseMessage, task_id: &str, ua_turn_seq: i32) -> BaseMessage {
    let mut msg = assistant.clone();
    apply_ua_pair_metadata(&mut msg, task_id, ua_turn_seq);
    msg
}

/// Stamp a list with task-ref + round metadata - mirrors Java
/// `stamp(List, taskId, round)`. Blank `task_id` returns copies unstamped;
/// system messages pass through unchanged.
pub fn stamp_list(msgs: &[BaseMessage], task_id: &str, round: i32) -> Vec<BaseMessage> {
    if msgs.is_empty() {
        return Vec::new();
    }
    if task_id.trim().is_empty() {
        return msgs.to_vec();
    }
    msgs.iter()
        .map(|m| {
            if m.role == "system" {
                m.clone()
            } else {
                let mut c = m.clone();
                apply_task_metadata(&mut c, task_id, round);
                c
            }
        })
        .collect()
}

fn apply_ua_pair_metadata(msg: &mut BaseMessage, task_id: &str, ua_turn_seq: i32) {
    let mut meta = metadata_map_owned(&msg.metadata);
    if !task_id.trim().is_empty() {
        meta.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::String(task_id.to_string()),
        );
    }
    if ua_turn_seq >= 0 {
        meta.insert(
            MessageMetadataKeys::UA_TURN_SEQ_KEY.to_string(),
            Value::Number(ua_turn_seq.into()),
        );
    }
    msg.metadata = some_or_none(meta);
}

fn apply_task_metadata(msg: &mut BaseMessage, task_id: &str, round: i32) {
    let mut meta = metadata_map_owned(&msg.metadata);
    if !task_id.trim().is_empty() {
        meta.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::String(task_id.to_string()),
        );
        if round >= 0 {
            meta.insert(
                MessageMetadataKeys::UATA_TAG_KEY.to_string(),
                Value::String(format!("{}_{}", task_id, round)),
            );
        }
    }
    msg.metadata = some_or_none(meta);
}

fn base_message(role: &str, content: Value) -> BaseMessage {
    BaseMessage {
        role: role.to_string(),
        content,
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn metadata_map_owned(meta: &Option<Value>) -> Map<String, Value> {
    match meta {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    }
}

fn some_or_none(m: Map<String, Value>) -> Option<Value> {
    if m.is_empty() {
        None
    } else {
        Some(Value::Object(m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_user_records_task_and_turn() {
        let msg = stamp_user("hi", "t1", 3);
        let meta = msg.metadata.unwrap().as_object().unwrap().clone();
        assert_eq!(meta[MessageMetadataKeys::TASK_REF_KEY], "t1");
        assert_eq!(meta[MessageMetadataKeys::UA_TURN_SEQ_KEY], 3);
    }

    #[test]
    fn stamp_user_skips_turn_when_negative() {
        let msg = stamp_user("hi", "t1", -1);
        let meta = msg.metadata.unwrap().as_object().unwrap().clone();
        assert!(meta.contains_key(MessageMetadataKeys::TASK_REF_KEY));
        assert!(!meta.contains_key(MessageMetadataKeys::UA_TURN_SEQ_KEY));
    }

    #[test]
    fn progress_event_base_rejects_plain_text_with_markers() {
        // Ordinary text containing stage=/mcp_task_id= must NOT be forged into
        // a progress envelope (prefix gate mirrors Java).
        assert!(progress_event_base("stage=working and mcp_task_id=mcp-9").is_none());
        assert!(progress_event_base("远程委派进度通知：agent-x").is_none()); // no markers
    }

    #[test]
    fn progress_event_base_extracts_fields() {
        let q = "远程委派进度通知：agent-x，stage=working，mcp_task_id=mcp-9。\n通知正文：\nx";
        let base = progress_event_base(q).unwrap();
        assert_eq!(base, "progress:agent-x:working:mcp-9");
    }

    #[test]
    fn progress_event_base_missing_fields() {
        assert!(progress_event_base("no markers here").is_none());
        assert!(progress_event_base("stage=working but no mcp").is_none());
    }

    #[test]
    fn ensure_event_id_no_overwrite() {
        let mut msg = base_message("user", Value::String("x".into()));
        ensure_event_id(&mut msg, "e1");
        assert_eq!(
            msg.metadata.as_ref().unwrap()[MessageMetadataKeys::METADATA_EVENT_ID],
            "e1"
        );
        // second call with different id must not overwrite
        ensure_event_id(&mut msg, "e2");
        assert_eq!(
            msg.metadata.as_ref().unwrap()[MessageMetadataKeys::METADATA_EVENT_ID],
            "e1"
        );
    }

    #[test]
    fn ensure_event_id_non_string_existing_counts_as_present() {
        // Java `String.valueOf(existing).isBlank()`: a numeric existing id
        // ("42") is non-blank -> no overwrite (as_str-only reads would miss it).
        let mut msg = base_message("user", Value::String("x".into()));
        let mut meta = metadata_map_owned(&msg.metadata);
        meta.insert(
            MessageMetadataKeys::METADATA_EVENT_ID.to_string(),
            Value::Number(42.into()),
        );
        msg.metadata = some_or_none(meta);
        ensure_event_id(&mut msg, "e-new");
        assert_eq!(
            msg.metadata.as_ref().unwrap()[MessageMetadataKeys::METADATA_EVENT_ID],
            42
        );
    }

    #[test]
    fn ensure_event_id_whitespace_existing_is_overwritten() {
        // Java `isBlank` treats whitespace-only as absent -> the new id wins
        // (rust's old `is_empty` check would have kept the whitespace).
        let mut msg = base_message("user", Value::String("x".into()));
        let mut meta = metadata_map_owned(&msg.metadata);
        meta.insert(
            MessageMetadataKeys::METADATA_EVENT_ID.to_string(),
            Value::String("   ".to_string()),
        );
        msg.metadata = some_or_none(meta);
        ensure_event_id(&mut msg, "e-real");
        assert_eq!(
            msg.metadata.as_ref().unwrap()[MessageMetadataKeys::METADATA_EVENT_ID],
            "e-real"
        );
    }

    #[test]
    fn stamp_list_skips_system_and_blanks() {
        let msgs = vec![
            base_message("system", Value::String("s".into())),
            base_message("user", Value::String("u".into())),
        ];
        // blank task_id -> copies only
        let out = stamp_list(&msgs, "  ", 0);
        assert!(out[0].metadata.is_none());
        assert!(out[1].metadata.is_none());

        let out = stamp_list(&msgs, "t1", 2);
        assert!(out[0].metadata.is_none()); // system untouched
        let m = out[1].metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(m[MessageMetadataKeys::UATA_TAG_KEY], "t1_2");
    }

    #[test]
    fn mark_ephemeral_skips_system() {
        let msgs = vec![
            base_message("system", Value::String("s".into())),
            base_message("user", Value::String("u".into())),
        ];
        let out = mark_model_call_ephemeral_list(&msgs);
        assert!(out[0].metadata.is_none());
        assert_eq!(
            out[1].metadata.as_ref().unwrap()[MessageMetadataKeys::MODEL_CALL_EPHEMERAL_KEY],
            true
        );
    }
}
