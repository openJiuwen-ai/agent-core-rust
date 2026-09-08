//! Commits message pairs atomically to the shared session buffer:
//! User+Assistant (UA) or Tool(s)+Assistant (TA). Mirrors Java `UaCommitHelper`.
//!
//! Rust operates on the unified [`BaseMessage`] (matching the rust
//! [`MessageStamper`] and `ModelContext`'s `Vec<BaseMessage>` buffer), where
//! Java used the polymorphic `UserMessage`/`AssistantMessage`/`ToolMessage`
//! subclasses. `role` distinguishes them; `ToolMessage.toolCallId` maps to
//! `BaseMessage.tool_call_id`.
//!
//! Rust `add_messages` is `async`, so the commit entry points are `async` too;
//! callers in `ReactLoop`/`MatcherResultHandler` will `.await` them.
//!
//! `maybePersistCheckpoint` (Java: flush buffer into `session.state("context")`
//! via `SessionLockedModelContext.unwrapFully` → `SessionModelContext.sessionRef()`
//! → `Session.getState/updateState`) writes into
//! [`super::session_shared_context_buffer`] so a concurrent barge turn's
//! `create_context` / `commitPlaceholders` can see mid-loop UA/TA commits.
//! Gated by the process-wide `checkpoint_persist_enabled` flag (set when
//! parallel session queries are enabled — see `wire_checkpoint_persist`).

use std::sync::atomic::{AtomicBool, Ordering};

use regex::Regex;
use std::sync::OnceLock;

use crate::common::logging::Loggers;
use crate::context_engine::context::ModelContext;
use crate::duplexagent::schema::message_stamper::{
    stamp_assistant, stamp_background_completion_assistant, stamp_background_completion_list,
    stamp_background_completion_user, stamp_list, stamp_progress_event_ids, stamp_user,
};
use crate::foundation::llm::BaseMessage;

use super::ua_commit_listener::UaCommitListener;

const LOG_PREVIEW_MAX: usize = 160;

static CHECKPOINT_PERSIST_ENABLED: AtomicBool = AtomicBool::new(false);

fn progress_stage_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)stage=([a-z_]+)").unwrap())
}

/// Enable/disable checkpoint persist (API parity with Java
/// `setCheckpointPersistEnabled`).
pub fn set_checkpoint_persist_enabled(enabled: bool) {
    CHECKPOINT_PERSIST_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn is_checkpoint_persist_enabled() -> bool {
    CHECKPOINT_PERSIST_ENABLED.load(Ordering::Relaxed)
}

/// Build a single-text `AssistantMessage`-shaped `BaseMessage` (role=assistant)
/// from raw answer text - mirrors the Java `commitUaPair(.., String answerText, ..)`
/// overload that wraps `new AssistantMessage(answerText != null ? answerText : "")`.
fn assistant_from_text(answer_text: Option<&str>) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: serde_json::Value::String(answer_text.unwrap_or("").to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

/// Commit a User+Assistant pair to the context buffer - mirrors Java
/// `commitUaPair(ModelContext, query, AssistantMessage, taskId, uaTurnSeq, sessionId, listener)`.
pub async fn commit_ua_pair(
    context: &mut ModelContext,
    query: &str,
    assistant: &BaseMessage,
    task_id: &str,
    ua_turn_seq: i32,
    session_id: &str,
    listener: Option<&dyn UaCommitListener>,
) {
    let user = stamp_user(query, task_id, ua_turn_seq);
    let stamped_assistant = stamp_assistant(assistant, task_id, ua_turn_seq);
    let pair = vec![user, stamped_assistant.clone()];
    let checkpoint_size = add_messages_pair(context, pair).await;
    let tc_ids: Vec<String> = assistant
        .tool_calls
        .as_ref()
        .map(|tcs| {
            tcs.iter()
                .filter_map(|tc| tc.id.as_ref())
                .filter(|id| !id.trim().is_empty())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    log_checkpoint_commit(
        "UA",
        session_id,
        task_id,
        Some(ua_turn_seq),
        None,
        query,
        assistant.content_str().as_str(),
        &tc_ids,
        checkpoint_size,
    );
    maybe_persist_checkpoint(context);
    if let Some(listener) = listener {
        listener.on_ua_pair_committed(session_id, ua_turn_seq);
    }
}

/// `commitUaPair` overload taking raw answer text instead of an
/// `AssistantMessage`. Mirrors the Java 2-arg `String answerText` overload.
pub async fn commit_ua_pair_text(
    context: &mut ModelContext,
    query: &str,
    answer_text: Option<&str>,
    task_id: &str,
    ua_turn_seq: i32,
    session_id: &str,
    listener: Option<&dyn UaCommitListener>,
) {
    let assistant = assistant_from_text(answer_text);
    commit_ua_pair(
        context,
        query,
        &assistant,
        task_id,
        ua_turn_seq,
        session_id,
        listener,
    )
    .await;
}

/// Commit synthetic User+Assistant for a background delegation completion round.
/// Does not notify `UaCommitListener` (not a real user turn). Mirrors Java
/// `commitBackgroundCompletionUaPair`.
pub async fn commit_background_completion_ua_pair(
    context: &mut ModelContext,
    query: &str,
    assistant: &BaseMessage,
    task_id: &str,
    session_id: &str,
) {
    let mut user = stamp_background_completion_user(query, task_id);
    let mut stamped_assistant = stamp_background_completion_assistant(assistant, task_id);
    stamp_progress_event_ids(query, &mut user, &mut stamped_assistant);
    let pair = vec![user, stamped_assistant.clone()];
    let checkpoint_size = add_messages_pair(context, pair).await;
    log_checkpoint_commit(
        "N",
        session_id,
        task_id,
        None,
        extract_progress_stage(query).as_deref(),
        query,
        assistant.content_str().as_str(),
        &[],
        checkpoint_size,
    );
    maybe_persist_checkpoint(context);
}

/// Commit Tool(s)+Assistant for a background delegation completion round.
/// Mirrors Java `commitBackgroundCompletionTaPair`.
pub async fn commit_background_completion_ta_pair(
    context: &mut ModelContext,
    tool_messages: &[BaseMessage],
    assistant: &BaseMessage,
    task_id: &str,
    round: i32,
) {
    if tool_messages.is_empty() {
        return;
    }
    let mut pair: Vec<BaseMessage> =
        stamp_background_completion_list(tool_messages, task_id, round);
    pair.push(stamp_background_completion_assistant(assistant, task_id));
    let first_tool_content = first_tool_content(tool_messages);
    let tool_call_ids = tool_call_ids(tool_messages);
    let checkpoint_size = add_messages_pair(context, pair).await;
    log_checkpoint_commit(
        "TA_BG",
        context.session_id(),
        task_id,
        Some(round),
        extract_progress_stage(&first_tool_content).as_deref(),
        &first_tool_content,
        assistant.content_str().as_str(),
        &tool_call_ids,
        checkpoint_size,
    );
    maybe_persist_checkpoint(context);
}

/// Commit Tool message(s) and the following Assistant reply atomically (TA
/// pair). Does not write `UA_TURN_SEQ_KEY`; only `TASK_REF_KEY` (and round tag
/// on tools). Mirrors Java `commitTaPair`.
pub async fn commit_ta_pair(
    context: &mut ModelContext,
    tool_messages: &[BaseMessage],
    assistant: &BaseMessage,
    task_id: &str,
    round: i32,
) {
    if tool_messages.is_empty() {
        return;
    }
    // Plain stamp (task-ref + round tag only) — mirrors Java `commitTaPair`
    // using `MessageStamper.stamp(list, taskId, round)`. The
    // `background_completion` metadata flag belongs to the bg-specific
    // `commit_background_completion_ta_pair`, not to FG/UA-atomicity TA pairs.
    let mut pair: Vec<BaseMessage> = stamp_list(tool_messages, task_id, round);
    pair.push(stamp_assistant(assistant, task_id, -1));
    let first_tool_content = first_tool_content(tool_messages);
    let tool_call_ids = tool_call_ids(tool_messages);
    let checkpoint_size = add_messages_pair(context, pair).await;
    log_checkpoint_commit(
        "TA",
        context.session_id(),
        task_id,
        Some(round),
        None,
        &first_tool_content,
        assistant.content_str().as_str(),
        &tool_call_ids,
        checkpoint_size,
    );
    maybe_persist_checkpoint(context);
}

/// Append a pair and return the resulting buffer size (`-1` if the buffer is
/// somehow empty after the call). Mirrors Java `addMessagesPair`.
async fn add_messages_pair(context: &mut ModelContext, pair: Vec<BaseMessage>) -> i32 {
    let updated = context.add_messages(pair).await;
    if updated.is_empty() {
        -1
    } else {
        updated.len() as i32
    }
}

/// Flush the committed buffer into the shared session context store so
/// concurrent `createContext` / placeholder commits see unsaved UA/TA.
/// Mirrors Java `UaCommitHelper.maybePersistCheckpoint`.
fn maybe_persist_checkpoint(context: &ModelContext) {
    if !is_checkpoint_persist_enabled() {
        return;
    }
    super::session_shared_context_buffer::persist_messages(
        context.session_id(),
        context.context_id(),
        context.get_messages().to_vec(),
    );
}

#[allow(clippy::too_many_arguments)]
fn log_checkpoint_commit(
    kind: &str,
    session_id: &str,
    task_id: &str,
    seq_or_round: Option<i32>,
    stage: Option<&str>,
    user_or_tool_preview: &str,
    assistant_preview: &str,
    tool_call_ids: &[String],
    checkpoint_size: i32,
) {
    let ids = if tool_call_ids.is_empty() {
        "-".to_string()
    } else {
        tool_call_ids.join(",")
    };
    Loggers::agent().info(&format!(
        "[CHECKPOINT-COMMIT] kind={}, sessionId={}, taskId={}, seq={}, stage={}, \
             toolCallIds={}, checkpointSize={}, U/N_preview={}, A_preview={}",
        kind,
        if session_id.is_empty() {
            "-"
        } else {
            session_id
        },
        if task_id.is_empty() { "-" } else { task_id },
        seq_or_round.map_or("-".to_string(), |v| v.to_string()),
        stage.unwrap_or("-"),
        ids,
        checkpoint_size,
        preview(user_or_tool_preview),
        preview(assistant_preview),
    ));
}

/// Collect non-blank `tool_call_id`s from tool messages - mirrors Java
/// `toolCallIds(List<ToolMessage>)`.
fn tool_call_ids(tool_messages: &[BaseMessage]) -> Vec<String> {
    tool_messages
        .iter()
        .filter_map(|m| m.tool_call_id.as_ref())
        .filter(|id| !id.trim().is_empty())
        .cloned()
        .collect()
}

/// Stringify the first tool message's content (or empty) - mirrors Java
/// `firstToolContent` returning `null` when absent (rust uses `String::new()`
/// to keep callers branch-free, matching the `String` return shape).
fn first_tool_content(tool_messages: &[BaseMessage]) -> String {
    match tool_messages.first() {
        Some(m) => m.content_str(),
        None => String::new(),
    }
}

/// Extract `stage=xxx` from a progress-query string - mirrors Java
/// `extractProgressStage`.
fn extract_progress_stage(text: &str) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    progress_stage_re()
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// Truncate a log preview to `LOG_PREVIEW_MAX` chars on one line - mirrors
/// Java `preview`.
fn preview(text: &str) -> String {
    let normalized = text.replace('\n', " ").trim().to_string();
    if normalized.len() <= LOG_PREVIEW_MAX {
        normalized
    } else {
        // char boundary: LOG_PREVIEW_MAX is a small ascii count, safe to slice.
        let mut end = LOG_PREVIEW_MAX;
        while !normalized.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &normalized[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;

    fn assistant(content: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool_msg(id: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            tool_call_id: Some(id.to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[tokio::test]
    async fn commit_ua_pair_stamps_and_appends() {
        let mut ctx = ModelContext::new("s1", 200);
        commit_ua_pair(&mut ctx, "hi", &assistant("hello"), "t1", 3, "s1", None).await;
        let msgs = ctx.get_messages();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].role, "assistant");
        let user_meta = msgs[0].metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(user_meta[MessageMetadataKeys::TASK_REF_KEY], "t1");
        assert_eq!(user_meta[MessageMetadataKeys::UA_TURN_SEQ_KEY], 3);
    }

    #[tokio::test]
    async fn commit_ua_pair_text_null_coerces_to_empty() {
        let mut ctx = ModelContext::new("s1", 200);
        commit_ua_pair_text(&mut ctx, "q", None, "t1", 1, "s1", None).await;
        let msgs = ctx.get_messages();
        assert_eq!(msgs[1].content_str(), "");
    }

    #[tokio::test]
    async fn commit_ua_pair_notifies_listener() {
        struct CountingListener {
            seen: std::sync::Arc<std::sync::atomic::AtomicI32>,
        }
        impl UaCommitListener for CountingListener {
            fn on_ua_pair_committed(&self, _session_id: &str, ua_turn_seq: i32) {
                self.seen
                    .fetch_add(ua_turn_seq, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
        let listener = CountingListener { seen: seen.clone() };
        let mut ctx = ModelContext::new("s1", 200);
        commit_ua_pair(
            &mut ctx,
            "q",
            &assistant("a"),
            "t1",
            5,
            "s1",
            Some(&listener),
        )
        .await;
        assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 5);
    }

    #[tokio::test]
    async fn commit_background_completion_ua_pair_stamps_metadata() {
        let mut ctx = ModelContext::new("s1", 200);
        commit_background_completion_ua_pair(
            &mut ctx,
            "远程委派进度通知：agent-x，stage=working，mcp_task_id=mcp-9。",
            &assistant("done"),
            "t1",
            "s1",
        )
        .await;
        let msgs = ctx.get_messages();
        assert_eq!(msgs.len(), 2);
        let user_meta = msgs[0].metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(
            user_meta[MessageMetadataKeys::METADATA_BACKGROUND_COMPLETION],
            serde_json::Value::Bool(true)
        );
        // progress event ids stamped on both
        assert!(user_meta.contains_key(MessageMetadataKeys::METADATA_EVENT_ID));
        let asst_meta = msgs[1].metadata.as_ref().unwrap().as_object().unwrap();
        assert!(asst_meta.contains_key(MessageMetadataKeys::METADATA_EVENT_ID));
    }

    #[tokio::test]
    async fn commit_background_completion_ta_pair_skips_when_no_tools() {
        let mut ctx = ModelContext::new("s1", 200);
        commit_background_completion_ta_pair(&mut ctx, &[], &assistant("a"), "t1", 0).await;
        assert!(ctx.get_messages().is_empty());
    }

    #[tokio::test]
    async fn commit_ta_pair_appends_tools_then_assistant() {
        let mut ctx = ModelContext::new("s1", 200);
        let tools = vec![tool_msg("tc1", "result1"), tool_msg("tc2", "result2")];
        commit_ta_pair(&mut ctx, &tools, &assistant("final"), "t1", 2).await;
        let msgs = ctx.get_messages();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].role, "tool");
        assert_eq!(msgs[1].role, "tool");
        assert_eq!(msgs[2].role, "assistant");
        // round tag present on tools
        let m = msgs[0].metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(m[MessageMetadataKeys::UATA_TAG_KEY], "t1_2");
    }

    #[test]
    fn tool_call_ids_filters_blank() {
        let tools = vec![tool_msg("id1", "r1"), {
            let mut m = tool_msg("", "r2");
            m.tool_call_id = Some("  ".to_string());
            m
        }];
        assert_eq!(tool_call_ids(&tools), vec!["id1"]);
    }

    #[test]
    fn extract_progress_stage_finds_marker() {
        assert_eq!(
            extract_progress_stage("stage=working here").as_deref(),
            Some("working")
        );
        assert!(extract_progress_stage("no marker").is_none());
        assert!(extract_progress_stage("").is_none());
        // case-insensitive
        assert_eq!(
            extract_progress_stage("STAGE=ready").as_deref(),
            Some("ready")
        );
    }

    #[test]
    fn preview_truncates_and_collapses_newlines() {
        let short = preview("line1\nline2");
        assert_eq!(short, "line1 line2");
        let long = "x".repeat(LOG_PREVIEW_MAX + 50);
        let p = preview(&long);
        assert!(p.ends_with("..."));
        assert!(p.len() <= LOG_PREVIEW_MAX + 3);
    }

    #[test]
    fn checkpoint_persist_flag_round_trips() {
        let was = is_checkpoint_persist_enabled();
        set_checkpoint_persist_enabled(true);
        assert!(is_checkpoint_persist_enabled());
        set_checkpoint_persist_enabled(was);
    }

    #[tokio::test]
    async fn commit_ua_pair_persists_to_shared_buffer_when_enabled() {
        use crate::duplexagent::ua::session_shared_context_buffer;
        use crate::foundation::llm::tool_call::ToolCall;

        let was = is_checkpoint_persist_enabled();
        set_checkpoint_persist_enabled(true);
        session_shared_context_buffer::clear_session("sess-ckpt");

        let mut ctx = ModelContext::new("sess-ckpt", 200);
        let assistant = BaseMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String(String::new()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(vec![ToolCall::new(
                "call_navi",
                "navi-agent",
                r#"{"subtask":"导航去陆家嘴"}"#,
            )]),
            reasoning_content: None,
            metadata: None,
        };
        commit_ua_pair(
            &mut ctx,
            "导航去陆家嘴",
            &assistant,
            "task-1",
            0,
            "sess-ckpt",
            None,
        )
        .await;

        let loaded =
            session_shared_context_buffer::load_messages("sess-ckpt", "default_context_id")
                .expect("shared checkpoint");
        assert!(loaded.iter().any(|m| {
            m.role == "assistant"
                && m.tool_calls
                    .as_ref()
                    .is_some_and(|tc| tc.iter().any(|c| c.id.as_deref() == Some("call_navi")))
        }));

        session_shared_context_buffer::clear_session("sess-ckpt");
        set_checkpoint_persist_enabled(was);
    }
}
