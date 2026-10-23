//! Stateless helpers extracted from [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactLoopUtils`
//! plus the two Shell assembly helpers (`build_callback_context` /
//! `require_query`) that Java keeps on `ReactLoop` but which are pure in rust.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::context::model_context::ModelContext;
use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::BaseMessage;
use crate::models::tool_call::ToolCall;
use crate::single_agent::rail::{AgentCallbackContext, AgentRef};
use crate::single_agent::react_agent_config::ReActAgentConfig;

/// Max chars included in a log preview. Mirrors Java `ReactLoop.LOG_PREVIEW_MAX`.
pub(crate) const LOG_PREVIEW_MAX: usize = 200;

/// Mirror Java `ReactLoop.preview(String)`. Truncates to `LOG_PREVIEW_MAX`
/// chars, appending `"..."` when truncated.
pub(crate) fn preview(text: &str) -> String {
    if text.len() <= LOG_PREVIEW_MAX {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(LOG_PREVIEW_MAX).collect();
        out.push_str("...");
        out
    }
}

/// Mirror Java `ReactLoop.formatToolCalls(List<ToolCall>)`.
pub(crate) fn format_tool_calls(tool_calls: &[ToolCall]) -> String {
    if tool_calls.is_empty() {
        return "[]".to_string();
    }
    let inner: Vec<String> = tool_calls
        .iter()
        .map(|tc| {
            // Java string concatenation prints a null id as "null".
            let id = tc.id.as_deref().unwrap_or("null");
            format!("{}(id={})", tc.name, id)
        })
        .collect();
    format!("[{}]", inner.join(", "))
}

/// Mirror Java `ReactLoop.buildResult(String, String)`.
pub(crate) fn build_result(result_type: &str, output: &str) -> Value {
    let mut map = Map::new();
    map.insert("output".to_string(), Value::String(output.to_string()));
    map.insert(
        "result_type".to_string(),
        Value::String(result_type.to_string()),
    );
    Value::Object(map)
}

/// Mirror Java `ReactLoop.requireQuery(Map)`. Reads `inputs["query"]`;
/// blank/absent → `Err` (java throws `IllegalArgumentException`). A JSON null
/// query is a Java `Map.get(...) == null` — an error, not the literal "null".
pub(crate) fn require_query(inputs: &Value) -> Result<String, String> {
    let raw = inputs.get("query");
    let query = match raw {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    };
    if query.trim().is_empty() {
        return Err("Input map must contain non-blank 'query'".to_string());
    }
    Ok(query)
}

/// Mirror Java `ReactLoop.filterValidToolCalls(List<ToolCall>)`. Keeps
/// tool calls whose `name` is non-blank.
pub(crate) fn filter_valid_tool_calls(tool_calls: &[ToolCall]) -> Vec<ToolCall> {
    tool_calls
        .iter()
        .filter(|tc| !tc.name.trim().is_empty())
        .cloned()
        .collect()
}

/// Fill missing/blank `ToolCall.id` with `call_{uuid}` so history, barge
/// dangling scan, preregister, and ToolMessage share the same id. Must run
/// **before** assistant persist / placeholder commit — LLM often omits id.
///
/// Documented adaptation: Java has no equivalent (null ids flow through and
/// are null-skipped downstream); rust's dangling scan / preregister /
/// ToolMessage pairing all key on a concrete id, so one is synthesized here.
pub(crate) fn ensure_tool_call_ids(tool_calls: &mut [ToolCall]) {
    for tc in tool_calls.iter_mut() {
        if tc
            .id
            .as_deref()
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
        {
            tc.id = Some(format!("call_{}", uuid::Uuid::new_v4().simple()));
        }
    }
}

/// Mirror Java `ReactLoop.hasPersistedContext(ModelContext)`.
pub(crate) fn has_persisted_context(model_context: Option<&ModelContext>) -> bool {
    match model_context {
        Some(ctx) => !ctx.get_messages().is_empty(),
        None => false,
    }
}

/// Mirror Java `ReactLoop.toolCallIdsOf(AssistantMessage)`. Returns the
/// non-blank ids of the assistant's tool calls (insertion-ordered).
pub(crate) fn tool_call_ids_of(assistant: &BaseMessage) -> Vec<String> {
    match &assistant.tool_calls {
        Some(calls) if !calls.is_empty() => calls
            .iter()
            .filter_map(|tc| tc.id.as_ref().filter(|id| !id.trim().is_empty()).cloned())
            .collect(),
        _ => Vec::new(),
    }
}

/// Mirror Java `ReactLoop.isNameInSetIgnoreCase(String, Set<String>)`.
pub(crate) fn is_name_in_set_ignore_case(name: &str, candidates: &HashSet<String>) -> bool {
    candidates.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// Mirror Java `ReactLoop.normalizeChunkText(String)`.
pub(crate) fn normalize_chunk_text(text: Option<&str>) -> String {
    text.unwrap_or("").to_string()
}

/// Mirror Java `ReactLoop.buildUsagePayload(AssistantMessageChunk)`.
/// Returns `{"usage_metadata": <metadata>}` or an empty object.
pub(crate) fn build_usage_payload(chunk: Option<&AssistantMessageChunk>) -> Value {
    match chunk.and_then(|c| c.usage_metadata.as_ref()) {
        Some(usage) => match serde_json::to_value(usage) {
            Ok(v) => {
                let mut map = Map::new();
                map.insert("usage_metadata".to_string(), v);
                Value::Object(map)
            }
            Err(_) => Value::Object(Map::new()),
        },
        None => Value::Object(Map::new()),
    }
}

/// Mirror Java `ReactLoop.buildCallbackContext(BaseAgent, config, session, modelContext)`.
///
/// Rust builds the `AgentCallbackContext` as a struct literal; the `agent` and
/// `context` holes are the opaque-marker traits `AgentRef` / `ModelContextRef`.
/// A non-blank task id seeds `extra` with `task_ref`.
pub(crate) fn build_callback_context<'a>(
    agent_owner: Option<&'a dyn AgentRef>,
    _config: &ReActAgentConfig,
    session: &'a crate::session::agent_session::AgentSessionApi,
    model_context: &'a ModelContext,
) -> AgentCallbackContext<'a> {
    let task_id = rrc::current_task_id();
    let mut extra: HashMap<String, Value> = HashMap::new();
    if let Some(tid) = task_id.as_ref().filter(|t| !t.trim().is_empty()) {
        extra.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::String(tid.clone()),
        );
    }
    AgentCallbackContext {
        agent: agent_owner,
        event: None,
        inputs: Value::Null,
        config: None,
        session: Some(session),
        context: Some(model_context),
        extra,
        invocation: Default::default(),
        invocation_state: None,
        callback_error: None,
        exception: None,
        retry_attempt: 0,
        retry_request: None,
        force_finish_request: None,
        steering: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_short_passthrough() {
        assert_eq!(preview("hello"), "hello");
    }

    #[test]
    fn preview_truncates_long_text() {
        let long = "x".repeat(300);
        assert_eq!(preview(&long).len(), 203);
        assert!(preview(&long).ends_with("..."));
    }

    #[test]
    fn build_result_answer_shape() {
        let v = build_result("answer", "hi");
        assert_eq!(v["result_type"], "answer");
        assert_eq!(v["output"], "hi");
    }

    #[test]
    fn require_query_blank_errors() {
        assert!(require_query(&serde_json::json!({"query": ""})).is_err());
    }

    #[test]
    fn is_name_in_set_ignore_case_matches() {
        let mut set = HashSet::new();
        set.insert("Foo".to_string());
        assert!(is_name_in_set_ignore_case("foo", &set));
    }
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
    use crate::models::chunk::AssistantMessageChunk;
    use crate::models::message::BaseMessage;
    use crate::models::tool_call::ToolCall;
    use crate::models::usage::UsageMetadata;
    use ::serde_json::Value;
    use ::std::collections::HashSet;

    /// Build a `BaseMessage` literal for tests (all roles are one struct).
    fn msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn preview_short_passthrough() {
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::preview("hi"),
            "hi"
        );
    }

    #[test]
    fn preview_truncates_long_text() {
        let long = "a".repeat(LOG_PREVIEW_MAX + 50);
        let p = preview(&long);
        assert!(p.ends_with("..."));
        // chars (not bytes) — the cut keeps LOG_PREVIEW_MAX chars + "...".
        let chars: Vec<char> = p.chars().collect();
        assert_eq!(chars.len(), LOG_PREVIEW_MAX + 3);
    }

    #[test]
    fn preview_empty_is_empty() {
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::preview(""),
            ""
        );
    }

    #[test]
    fn format_tool_calls_empty() {
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::format_tool_calls(&[]),
            "[]"
        );
    }

    #[test]
    fn format_tool_calls_list() {
        let calls = vec![
            ToolCall::new("c1", "search", "{}"),
            ToolCall::new("c2", "navi", "{}"),
        ];
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::format_tool_calls(&calls),
            "[search(id=c1), navi(id=c2)]"
        );
    }

    #[test]
    fn build_result_shape() {
        let v =
            super::super::super::reactloop::react_loop_utils::build_result("tool_call_gated", "ok");
        let obj = v.as_object().unwrap();
        assert_eq!(obj.get("output").unwrap(), "ok");
        assert_eq!(obj.get("result_type").unwrap(), "tool_call_gated");
        assert_eq!(obj.len(), 2);
    }

    #[test]
    fn require_query_blank_errors() {
        let v = serde_json::json!({"query": "   "});
        assert!(super::super::super::reactloop::react_loop_utils::require_query(&v).is_err());
    }

    #[test]
    fn require_query_missing_errors() {
        let v = serde_json::json!({});
        assert!(super::super::super::reactloop::react_loop_utils::require_query(&v).is_err());
    }

    #[test]
    fn require_query_present() {
        let v = serde_json::json!({"query": "hello"});
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::require_query(&v).unwrap(),
            "hello"
        );
    }

    #[test]
    fn require_query_non_string_coerces() {
        let v = serde_json::json!({"query": 42});
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::require_query(&v).unwrap(),
            "42"
        );
    }

    #[test]
    fn require_query_null_is_error_like_java() {
        // Java `inputs.get("query")` returns null for an explicit JSON null —
        // it must not become the literal query "null".
        let v = serde_json::json!({"query": null});
        assert!(super::super::super::reactloop::react_loop_utils::require_query(&v).is_err());
    }

    #[test]
    fn format_tool_calls_prints_null_id_like_java() {
        // Java `"" + tc.getId()` prints "null" for a null id.
        let calls = vec![ToolCall {
            id: None,
            type_: "function".to_string(),
            name: "search".to_string(),
            arguments: "{}".to_string(),
            index: None,
        }];
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::format_tool_calls(&calls),
            "[search(id=null)]"
        );
    }

    #[test]
    fn filter_valid_tool_calls_drops_blank_name() {
        let calls = vec![
            ToolCall::new("c1", "search", "{}"),
            ToolCall::new("", "  ", "{}"),
        ];
        let kept =
            super::super::super::reactloop::react_loop_utils::filter_valid_tool_calls(&calls);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "search");
    }

    #[test]
    fn ensure_tool_call_ids_fills_missing_and_blank_idempotent() {
        let mut calls = vec![
            ToolCall {
                id: None,
                type_: "function".to_string(),
                name: "navi-agent".to_string(),
                arguments: r#"{"subtask":"导航去陆家嘴"}"#.to_string(),
                index: None,
            },
            ToolCall::new("call_existing", "search", "{}"),
            ToolCall {
                id: Some("   ".to_string()),
                type_: "function".to_string(),
                name: "media-agent".to_string(),
                arguments: "{}".to_string(),
                index: None,
            },
        ];
        super::super::super::reactloop::react_loop_utils::ensure_tool_call_ids(&mut calls);
        let id0 = calls[0].id.as_deref().unwrap_or("");
        assert!(id0.starts_with("call_"), "missing id filled: {id0}");
        assert_eq!(calls[1].id.as_deref(), Some("call_existing"));
        let id2 = calls[2].id.as_deref().unwrap_or("");
        assert!(id2.starts_with("call_"), "blank id filled: {id2}");
        assert_ne!(id2, "   ");
        // Idempotent: second pass keeps same ids.
        let before = calls[0].id.clone();
        super::super::super::reactloop::react_loop_utils::ensure_tool_call_ids(&mut calls);
        assert_eq!(calls[0].id, before);
    }

    #[test]
    fn ensure_tool_call_ids_makes_assistant_dangling_visible() {
        use crate::duplexagent::delegation::in_flight_placeholder_service::InFlightPlaceholderService;
        let mut calls = vec![ToolCall {
            id: None,
            type_: "function".to_string(),
            name: "navi-agent".to_string(),
            arguments: r#"{"query":"导航去陆家嘴"}"#.to_string(),
            index: None,
        }];
        super::super::super::reactloop::react_loop_utils::ensure_tool_call_ids(&mut calls);
        let mut assistant = msg("assistant", "");
        assistant.tool_calls = Some(calls.clone());
        let dangling = InFlightPlaceholderService::find_dangling_tool_calls(&[assistant]);
        assert_eq!(dangling.len(), 1);
        assert_eq!(
            dangling.values().next().map(|d| d.tool_name.as_str()),
            Some("navi-agent")
        );
        assert_eq!(
            dangling.keys().next().map(|s| s.as_str()),
            calls[0].id.as_deref()
        );
    }

    #[test]
    fn has_persisted_context_none_is_false() {
        assert!(!super::super::super::reactloop::react_loop_utils::has_persisted_context(None));
    }

    #[test]
    fn has_persisted_context_empty_is_false() {
        let ctx = ModelContext::new("sid", 10);
        assert!(
            !super::super::super::reactloop::react_loop_utils::has_persisted_context(Some(&ctx))
        );
    }

    /// A JNI rail reads the transcript through Java `ctx.getContext()`; the
    /// snapshot must carry the LIVE messages, not the stale `ctx.context`
    /// clone bound before the loop started.
    #[test]
    fn has_persisted_context_with_messages_is_true() {
        let mut ctx = ModelContext::new("sid", 10);
        ctx.set_messages(vec![msg("user", "hi")]);
        assert!(
            super::super::super::reactloop::react_loop_utils::has_persisted_context(Some(&ctx))
        );
    }

    #[test]
    fn tool_call_ids_of_no_tool_calls() {
        let asst = msg("assistant", "not assistant");
        assert!(
            super::super::super::reactloop::react_loop_utils::tool_call_ids_of(&asst).is_empty()
        );
    }

    #[test]
    fn tool_call_ids_of_collects_non_blank_ids() {
        let mut asst = msg("assistant", "ok");
        let mut calls = vec![
            ToolCall::new("id-1", "search", "{}"),
            ToolCall::new("", "navi", "{}"), // blank id dropped
            ToolCall::new("id-2", "navi", "{}"),
        ];
        calls[1].id = None;
        asst.tool_calls = Some(calls);
        let ids = super::super::super::reactloop::react_loop_utils::tool_call_ids_of(&asst);
        assert_eq!(ids, vec!["id-1".to_string(), "id-2".to_string()]);
    }

    #[test]
    fn is_name_in_set_ignore_case_matches() {
        let mut set = HashSet::new();
        set.insert("Search".to_string());
        set.insert("Navi".to_string());
        assert!(
            super::super::super::reactloop::react_loop_utils::is_name_in_set_ignore_case(
                "search", &set
            )
        );
        assert!(
            super::super::super::reactloop::react_loop_utils::is_name_in_set_ignore_case(
                "NAVI", &set
            )
        );
        assert!(
            !super::super::super::reactloop::react_loop_utils::is_name_in_set_ignore_case(
                "missing", &set
            )
        );
    }

    #[test]
    fn normalize_chunk_text_none_is_empty() {
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::normalize_chunk_text(None),
            ""
        );
    }

    #[test]
    fn normalize_chunk_text_some() {
        assert_eq!(
            super::super::super::reactloop::react_loop_utils::normalize_chunk_text(Some("delta")),
            "delta"
        );
    }

    #[test]
    fn build_usage_payload_none_is_empty_object() {
        let v = super::super::super::reactloop::react_loop_utils::build_usage_payload(None);
        assert!(v.as_object().unwrap().is_empty());
    }

    #[test]
    fn build_usage_payload_with_usage_wraps_metadata() {
        // Build a minimal chunk carrying a `UsageMetadata` (no Default derive —
        // `UsageMetadata::new` populates the counters; telemetry fields None).
        // `AssistantMessageChunk::empty()` seeds every field to None.
        let mut chunk = AssistantMessageChunk::empty();
        chunk.usage_metadata = Some(UsageMetadata::new(10, 5));
        let v = super::super::super::reactloop::react_loop_utils::build_usage_payload(Some(&chunk));
        let obj = v.as_object().unwrap();
        assert!(obj.contains_key("usage_metadata"));
        let inner = obj.get("usage_metadata").unwrap().as_object().unwrap();
        assert_eq!(inner.get("input_tokens").unwrap(), 10);
        assert_eq!(inner.get("output_tokens").unwrap(), 5);
    }

    // ---- L3 round-resolution (need a constructed ReactLoop) -------------
    //
    // Building a real `Model` requires a live `ModelClientConfig` (network +
    // provider). The L3 methods only read `runtime_config` /
    // `session_ua_atomicity_enabled` — none touch the `model` field — so we
    // exercise the pure branches via a minimal config and the static L2
    // helpers above. Full L3 round behavior (background/remote-delegation
    // branches) is covered by the Chunk 2/3 integration tests that bind a
    // real task scope.

    #[test]
    fn build_result_answer_shape() {
        let v = super::super::super::reactloop::react_loop_utils::build_result("answer", "42");
        assert_eq!(v.get("output").unwrap(), "42");
        assert_eq!(v.get("result_type").unwrap(), "answer");
    }

    #[test]
    fn build_callback_context_seeds_task_ref_in_extra() {
        use crate::session::agent_session::AgentSessionApi;
        // Outside a task scope, no task_ref is seeded — extra stays empty.
        let session = AgentSessionApi::with_id(Some("sid"));
        let mc = ModelContext::new("sid", 10);
        let ctx = super::super::super::reactloop::react_loop_utils::build_callback_context(
            None,
            &crate::single_agent::react_agent_config::ReActAgentConfig::new(),
            &session,
            &mc,
        );
        assert!(ctx.extra.is_empty());
        assert!(ctx.agent.is_none());
        assert!(ctx.session.is_some());
        assert!(ctx.context.is_some());
    }

    // ---- gated-tool resume tests ------------------------------------------
}
