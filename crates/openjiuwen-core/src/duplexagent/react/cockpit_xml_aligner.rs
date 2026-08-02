//! Cockpit-style XML output alignment (Phase-3, core-rust-sink).
//!
//! Port of the BBP demo `CockpitXmlOutputAligner` +
//! `AlignCockpitXmlToolCallsRail` semantics. Cockpit SA prompts ask the model
//! to emit `<say>` / `<tool_call>` / `<function=...>` / `<parameter=...>` in
//! assistant content; the ReAct loop only executes native `tool_calls`. In
//! the java demo an AFTER_MODEL rail lifts the XML into native tool calls by
//! mutating the assistant message in place; on the rust path that rail
//! bridge is one-way (mutations never flow back), so the alignment is
//! inlined natively in the loop — same precedent as the deferred-A2A-handoff
//! inlining in `react_task_executor`.
//!
//! Applied unconditionally but gated on [`contains_cockpit_xml`]: for
//! non-cockpit content every entry point is a no-op, so non-cockpit agents
//! (navi/media/... whose java counterparts register no such rail) are
//! unaffected in practice — their models never emit these tags.

use regex::Regex;
use serde_json::{Map, Value};
use std::sync::LazyLock;

use crate::foundation::llm::message::AssistantMessage;
use crate::foundation::llm::tool_call::ToolCall;

static TOOL_CALL_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<tool_call\s*>(.*?)</tool_call\s*>").unwrap());
static FUNCTION_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<function\s*=\s*([^>\s/]+)\s*>(.*?)</function\s*>").unwrap());
static PARAMETER_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<parameter\s*=\s*([^>\s/]+)\s*>(.*?)</parameter\s*>").unwrap()
});
static SAY_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<say\s*>(.*?)</say\s*>").unwrap());
static REASON_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<reason\s*>.*?</reason\s*>").unwrap());
static SILENT_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<silent\s*/>").unwrap());

/// Java `containsCockpitXml`: any cockpit marker block present.
pub fn contains_cockpit_xml(content: &str) -> bool {
    if content.trim().is_empty() {
        return false;
    }
    TOOL_CALL_BLOCK.is_match(content)
        || SAY_BLOCK.is_match(content)
        || REASON_BLOCK.is_match(content)
        || SILENT_TAG.is_match(content)
}

/// Mirror of the java record `AlignedOutput`. `content` is `None` for the
/// unchanged result (caller keeps the original string).
#[derive(Debug, Clone, PartialEq)]
pub struct AlignedOutput {
    pub content: Option<String>,
    pub silent: bool,
    pub tool_calls: Vec<ToolCall>,
    pub mutated: bool,
}

impl AlignedOutput {
    fn unchanged(content: &str, existing: &[ToolCall]) -> Self {
        Self {
            content: None,
            silent: false,
            tool_calls: existing.to_vec(),
            mutated: false,
        }
    }
}

/// Java `align(content, existingCalls)`.
pub fn align(content: &str, existing_calls: &[ToolCall]) -> AlignedOutput {
    if content.trim().is_empty() {
        return AlignedOutput::unchanged(content, existing_calls);
    }

    let silent = SILENT_TAG.is_match(content)
        && !SAY_BLOCK.is_match(content)
        && !TOOL_CALL_BLOCK.is_match(content);
    if silent {
        return AlignedOutput {
            content: Some(String::new()),
            silent: true,
            tool_calls: Vec::new(),
            mutated: true,
        };
    }

    let xml_calls = parse_tool_calls(content);
    let has_native = !existing_calls.is_empty();
    let (effective_calls, mutated) = if has_native {
        (existing_calls.to_vec(), contains_cockpit_xml(content))
    } else if !xml_calls.is_empty() {
        (xml_calls.clone(), true)
    } else {
        (existing_calls.to_vec(), contains_cockpit_xml(content))
    };

    let visible = extract_visible_content(content);
    if !mutated && visible_equals(content, &visible) && xml_calls.is_empty() {
        return AlignedOutput::unchanged(content, existing_calls);
    }
    AlignedOutput {
        content: Some(visible),
        silent: false,
        tool_calls: effective_calls,
        mutated: true,
    }
}

/// Java `parseToolCalls`: one `ToolCall` per `<function=...>` inside every
/// `<tool_call>` block. `subtask` is mirrored to `query` when `query` is
/// absent (demo remote agents historically require `query`).
pub fn parse_tool_calls(content: &str) -> Vec<ToolCall> {
    let mut calls = Vec::new();
    for (index, block) in TOOL_CALL_BLOCK.captures_iter(content).enumerate() {
        let body = &block[1];
        for func in FUNCTION_BLOCK.captures_iter(body) {
            let name = func[1].trim().to_string();
            let mut args = parse_parameters(&func[2]);
            if !args.contains_key("query") {
                if let Some(subtask) = args.get("subtask").cloned() {
                    args.insert("query".to_string(), subtask);
                }
            }
            let arguments = Value::Object(args).to_string();
            let mut call = ToolCall::new(&xml_tool_id(), &name, &arguments);
            call.index = Some(index as u32);
            calls.push(call);
        }
    }
    calls
}

/// Java `xml-tool-" + UUID.randomUUID().toString().replace("-", "").substring(0, 16)`.
fn xml_tool_id() -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    format!("xml-tool-{}", &raw[..16])
}

fn parse_parameters(function_body: &str) -> Map<String, Value> {
    let mut args = Map::new();
    if function_body.trim().is_empty() {
        return args;
    }
    for param in PARAMETER_BLOCK.captures_iter(function_body) {
        args.insert(
            param[1].trim().to_string(),
            Value::String(param[2].trim().to_string()),
        );
    }
    args
}

/// Java `extractVisibleContent`: drop `<reason>` blocks; join non-empty
/// `<say>` parts with '\n'; when no `<say>`, strip tool-call blocks and
/// silent tags and trim what remains.
pub fn extract_visible_content(content: &str) -> String {
    let without_reason = REASON_BLOCK.replace_all(content, "");
    let say_parts: Vec<String> = SAY_BLOCK
        .captures_iter(&without_reason)
        .map(|c| c[1].trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if !say_parts.is_empty() {
        return say_parts.join("\n");
    }
    let stripped = TOOL_CALL_BLOCK.replace_all(&without_reason, "");
    let stripped = SILENT_TAG.replace_all(&stripped, "");
    stripped.trim().to_string()
}

fn visible_equals(original: &str, visible: &str) -> bool {
    original.trim() == visible.trim()
}

/// The rail-equivalent in-place mutation on the loop's assistant message.
/// No-op for non-cockpit content. Mirrors
/// `AlignCockpitXmlToolCallsRail.afterModelCall` (priority ordering is moot —
/// this runs before any AFTER_MODEL rails fire, so rails observe the aligned
/// message, same as the java priority=5-first ordering).
pub fn align_assistant_message(msg: &mut AssistantMessage) {
    let Some(content) = msg.content.as_str() else { return };
    if !contains_cockpit_xml(content) {
        return;
    }
    let existing = msg.tool_calls.clone().unwrap_or_default();
    let had_native = !existing.is_empty();
    let aligned = align(content, &existing);
    if !aligned.mutated {
        return;
    }
    msg.content = Value::String(aligned.content.unwrap_or_default());
    msg.tool_calls = if aligned.tool_calls.is_empty() {
        None
    } else {
        Some(aligned.tool_calls)
    };
    if had_native {
        log::info!(
            "[COCKPIT-XML] stripped cockpit XML from content; kept {} native tool call(s)",
            existing.len()
        );
    } else {
        log::info!(
            "[COCKPIT-XML] aligned {} tool call(s) from content XML",
            msg.tool_calls.as_ref().map(|c| c.len()).unwrap_or(0)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(calls: &[ToolCall]) -> Vec<&str> {
        calls.iter().map(|c| c.name.as_str()).collect()
    }

    /// Parity with BBP `AlignCockpitXmlToolCallsRailTest
    /// .afterModelCallLiftsXmlIntoNativeToolCalls`.
    #[test]
    fn lifts_xml_into_native_tool_calls() {
        let mut msg = AssistantMessage::new(
            "<say>稍等</say>\n<tool_call>\n<function=navi-agent>\n\
             <parameter=subtask>导航去世纪大道</parameter>\n</function>\n</tool_call>",
        );
        align_assistant_message(&mut msg);
        assert_eq!(msg.content, Value::String("稍等".to_string()));
        let calls = msg.tool_calls.expect("tool calls lifted");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "navi-agent");
        assert_eq!(calls[0].type_, "function");
        let args: Value = serde_json::from_str(&calls[0].arguments).unwrap();
        assert_eq!(args["subtask"], "导航去世纪大道");
        assert_eq!(args["query"], "导航去世纪大道", "subtask mirrored to query");
        assert!(
            calls[0].id.as_deref().is_some_and(|id| id.starts_with("xml-tool-")),
            "xml-tool id prefix"
        );
    }

    #[test]
    fn silent_tag_yields_empty_content_no_calls() {
        let aligned = align("<silent/>", &[]);
        assert!(aligned.silent && aligned.mutated);
        assert_eq!(aligned.content.as_deref(), Some(""));
        assert!(aligned.tool_calls.is_empty());
    }

    #[test]
    fn silent_loses_when_say_or_tool_call_present() {
        let aligned = align("<silent/><say>你好</say>", &[]);
        assert!(!aligned.silent);
        assert_eq!(aligned.content.as_deref(), Some("你好"));
    }

    #[test]
    fn non_cockpit_content_is_untouched() {
        let mut msg = AssistantMessage::new("为你找到多个咖啡店，选择第几个呢？");
        align_assistant_message(&mut msg);
        assert_eq!(
            msg.content,
            Value::String("为你找到多个咖啡店，选择第几个呢？".to_string())
        );
        assert!(msg.tool_calls.is_none());
    }

    #[test]
    fn existing_native_calls_survive_and_xml_is_stripped() {
        let native = ToolCall::new("call_1", "poi_search", "{}");
        let aligned = align("<say>查一下</say>", &[native]);
        assert!(aligned.mutated, "content mutated (xml stripped)");
        assert_eq!(aligned.content.as_deref(), Some("查一下"));
        assert_eq!(names(&aligned.tool_calls), vec!["poi_search"]);
    }

    #[test]
    fn parallel_tool_call_blocks_each_produce_a_call() {
        let content = "<say>好，这就安排。</say>\
            <tool_call><function=carcontrol-agent>\
            <parameter=subtask>打开空调</parameter></function></tool_call>\
            <tool_call><function=future-act-agent>\
            <parameter=subtask>当我上车时打开车窗</parameter></function></tool_call>";
        let aligned = align(content, &[]);
        assert_eq!(
            names(&aligned.tool_calls),
            vec!["carcontrol-agent", "future-act-agent"]
        );
        assert_eq!(aligned.content.as_deref(), Some("好，这就安排。"));
    }

    #[test]
    fn reason_block_is_stripped_from_visible_content() {
        let aligned = align("<reason>想两步</reason><say>答复</say>", &[]);
        assert_eq!(aligned.content.as_deref(), Some("答复"));
    }

    #[test]
    fn query_param_is_not_overwritten_by_subtask() {
        let content = "<tool_call><function=search>\
            <parameter=query>原样</parameter>\
            <parameter=subtask>别覆盖</parameter></function></tool_call>";
        let calls = parse_tool_calls(content);
        let args: Value = serde_json::from_str(&calls[0].arguments).unwrap();
        assert_eq!(args["query"], "原样");
        assert_eq!(args["subtask"], "别覆盖");
    }

    #[test]
    fn visible_text_outside_say_is_kept_when_no_say_block() {
        assert_eq!(
            extract_visible_content("<reason>r</reason>普通答复文本"),
            "普通答复文本"
        );
    }

    #[test]
    fn multi_say_parts_join_with_newline() {
        assert_eq!(
            extract_visible_content("<say>第一句</say><say>第二句</say>"),
            "第一句\n第二句"
        );
    }
}
