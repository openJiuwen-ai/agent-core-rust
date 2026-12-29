//! 紧凑 `<tool_call>` 解析。
//!
//! 该格式来自 OpenAI 兼容后端：模型输出
//! `<tool_call>toolName(arg=value, ...)</tool_call>`，而不是标准
//! `tool_calls`。core 只负责语法解析和**可配置**的名称归一；业务工具名、
//! 参数别名、默认值和允许列表都由宿主通过 [`CompactToolCallConfig`] 注入。
//! 未知或畸形输出只记 error，绝不执行。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::duplexagent::voice::FcOutcome;
use crate::models::tool_call::ToolCall;

static TOOL_CALL_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<tool_call\s*>(.*?)</tool_call\s*>").unwrap());
static PAREN_CALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)^\s*([A-Za-z_][A-Za-z0-9_.]*)\s*\((.*)\)\s*$").unwrap());
static BARE_CALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)^\s*([A-Za-z_][A-Za-z0-9_.]*)\s*\)?\s*$").unwrap());
static ASSIGN_CALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)^\s*([A-Za-z_][A-Za-z0-9_.]*)\s*=\s*(.+?)\)?\s*$").unwrap());
static SIMPLE_VALUE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_.]*$").unwrap());

/// 紧凑工具调用的可注入归一配置。
///
/// 配置方法将工具别名转换为小写，只保留 ASCII 字母和数字。
/// 参数别名只去除首尾空白并转为 ASCII 小写，保留中间的分隔符。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CompactToolCallConfig {
    /// 模型工具名（归一后）→ 已注册工具名。
    pub tool_aliases: BTreeMap<String, String>,
    /// 参数名（小写）→ 规范参数名。
    pub argument_aliases: BTreeMap<String, String>,
    /// 视为 reject 的工具名（归一后）；默认只有 `reject`。
    pub reject_tools: BTreeSet<String>,
    /// 直接作为自然语言 Answer 的工具：工具名 -> 承载文本的参数名。
    /// 例如 `clarify -> message`。
    pub answer_tools: BTreeMap<String, String>,
    /// 当前没有执行实现、直接回答“暂不支持”的工具名。
    pub unsupported_tools: BTreeSet<String>,
    /// 可选工具白名单（规范工具名）；`Some` 时白名单外的名称记为解析错误。
    pub allowed_tools: Option<BTreeSet<String>>,
}

impl Default for CompactToolCallConfig {
    fn default() -> Self {
        Self {
            tool_aliases: BTreeMap::new(),
            argument_aliases: BTreeMap::new(),
            reject_tools: BTreeSet::from(["reject".to_string()]),
            answer_tools: BTreeMap::new(),
            unsupported_tools: BTreeSet::new(),
            allowed_tools: None,
        }
    }
}

impl CompactToolCallConfig {
    /// 空配置：保留模型输出的工具名和参数名，只识别 `reject`。
    pub fn new() -> Self {
        Self::default()
    }

    /// 批量注入工具名别名。
    pub fn with_tool_aliases<A, B, I>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = (A, B)>,
        A: AsRef<str>,
        B: Into<String>,
    {
        for (alias, canonical) in aliases {
            self.insert_tool_alias(alias, canonical);
        }
        self
    }

    /// 注入一条工具名别名。
    pub fn insert_tool_alias(&mut self, alias: impl AsRef<str>, canonical: impl Into<String>) {
        self.tool_aliases
            .insert(normalize_name(alias.as_ref()), canonical.into());
    }

    /// 批量注入参数名别名。
    pub fn with_argument_aliases<A, B, I>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = (A, B)>,
        A: AsRef<str>,
        B: Into<String>,
    {
        for (alias, canonical) in aliases {
            self.insert_argument_alias(alias, canonical);
        }
        self
    }

    /// 注入一条参数名别名。
    pub fn insert_argument_alias(&mut self, alias: impl AsRef<str>, canonical: impl Into<String>) {
        self.argument_aliases
            .insert(normalize_argument(alias.as_ref()), canonical.into());
    }

    /// 批量注入 reject 工具名。
    pub fn with_reject_tools<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.reject_tools = names
            .into_iter()
            .map(|name| normalize_name(name.as_ref()))
            .collect();
        self
    }

    /// 注入“直接回答”的工具映射；key 为工具名，value 为文本参数名。
    pub fn with_answer_tools<A, B, I>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = (A, B)>,
        A: AsRef<str>,
        B: Into<String>,
    {
        for (tool, argument) in tools {
            self.answer_tools
                .insert(normalize_name(tool.as_ref()), argument.into());
        }
        self
    }

    /// 注入“暂不支持”的工具名。
    pub fn with_unsupported_tools<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.unsupported_tools = names
            .into_iter()
            .map(|name| normalize_name(name.as_ref()))
            .collect();
        self
    }

    /// 设置工具白名单；规范工具名必须已在 `tool_aliases` 的目标集合中。
    pub fn with_allowed_tools<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_tools = Some(names.into_iter().map(Into::into).collect());
        self
    }
}

/// 解析结果；`errors` 非空时调用方应把本轮视为 `FcOutcome::Error`，不要执行
/// `calls` 中的任何工具。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedFcOutput {
    /// 解析成功的工具调用。
    pub calls: Vec<ToolCall>,
    /// 显式 `reject` 的次数。
    pub reject_count: usize,
    /// 未知工具/畸形输出。
    pub errors: Vec<String>,
    /// 原始文本（去掉工具块后），用于 answer。
    pub text: String,
}

impl ParsedFcOutput {
    /// 是否只有 reject、没有工具与错误。
    pub fn is_reject(&self) -> bool {
        self.reject_count > 0 && self.calls.is_empty() && self.errors.is_empty()
    }

    /// 转成门控结果；错误优先于工具调用，避免执行未知工具。
    pub fn into_fc_outcome(self) -> FcOutcome {
        // 任何解析错误都优先返回 Error，绝不执行同轮已解析出的工具。
        if !self.errors.is_empty() {
            return FcOutcome::Error {
                reason: self.errors.join("; "),
            };
        }
        if self.is_reject() {
            return FcOutcome::Reject {
                reason: "fc rejected the turn".to_string(),
            };
        }
        if !self.calls.is_empty() {
            return FcOutcome::ToolCalls { calls: self.calls };
        }
        FcOutcome::Answer { text: self.text }
    }
}

/// 带注入配置的紧凑工具调用解析器。
#[derive(Debug, Clone, Default)]
pub struct CompactToolCallParser {
    config: CompactToolCallConfig,
}

impl CompactToolCallParser {
    /// 使用给定归一配置创建解析器。
    pub fn new(config: CompactToolCallConfig) -> Self {
        Self { config }
    }

    /// 当前配置。
    pub fn config(&self) -> &CompactToolCallConfig {
        &self.config
    }

    /// 解析一段模型输出。
    pub fn parse(&self, content: &str) -> ParsedFcOutput {
        parse_fc_output_with_config(content, &self.config)
    }
}

/// 文本是否仍包含 compact `<tool_call>` 标记（含 HTML 转义形式）。
///
/// 供 FC 适配器和 turn runtime 做最终安全门：即使解析器漏识别，也绝不把
/// 工具调用原文送去 TTS 或 DVM text feed。
pub fn contains_compact_tool_call(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("<tool_call") || lower.contains("&lt;tool_call")
}

/// 使用空配置解析一段 compact `<tool_call>` 文本。
///
/// 等价于 [`parse_fc_output_with_config`] + [`CompactToolCallConfig::default`]。
pub fn parse_fc_output(content: &str) -> ParsedFcOutput {
    parse_fc_output_with_config(content, &CompactToolCallConfig::default())
}

/// 使用注入配置解析一段 compact `<tool_call>` 文本。
pub fn parse_fc_output_with_config(
    content: &str,
    config: &CompactToolCallConfig,
) -> ParsedFcOutput {
    let content = content.trim();
    if content.is_empty() {
        return ParsedFcOutput::default();
    }

    let mut output = ParsedFcOutput::default();
    let mut matched = false;
    for block in TOOL_CALL_BLOCK.captures_iter(content) {
        matched = true;
        let raw = block.get(1).map_or("", |m| m.as_str()).trim();
        match parse_one_block(raw) {
            ParsedOne::Call { name, args } => {
                let call_index = output.calls.len();
                match normalize_call(&name, args, config, call_index) {
                    Normalized::Call(call) => output.calls.push(call),
                    Normalized::Reject => output.reject_count += 1,
                    Normalized::Answer(text) => {
                        if output.text.is_empty() {
                            output.text = text;
                        } else {
                            output.text.push('\n');
                            output.text.push_str(&text);
                        }
                    }
                    Normalized::Invalid(reason) => {
                        output.errors.push(format!("{raw}: {reason}"));
                    }
                }
            }
            ParsedOne::Invalid(reason) => output.errors.push(format!("{raw}: {reason}")),
        }
    }

    if !matched {
        // 没有工具块时视为普通回答；保留原文，交给调用方决定是否播报。
        output.text = content.to_string();
    } else {
        let residual = TOOL_CALL_BLOCK.replace_all(content, "").trim().to_string();
        if output.text.is_empty() {
            output.text = residual;
        } else if !residual.is_empty() {
            output.text.push('\n');
            output.text.push_str(&residual);
        }
    }
    output
}

enum ParsedOne {
    Call {
        name: String,
        args: Map<String, Value>,
    },
    Invalid(String),
}

fn parse_one_block(raw: &str) -> ParsedOne {
    if let Some(captures) = PAREN_CALL.captures(raw) {
        return match split_args(&captures[2]) {
            Ok(args) => ParsedOne::Call {
                name: captures[1].to_string(),
                args,
            },
            Err(reason) => ParsedOne::Invalid(reason),
        };
    }
    if let Some(captures) = ASSIGN_CALL.captures(raw) {
        let mut args = Map::new();
        args.insert("value".to_string(), parse_value(&captures[2]));
        return ParsedOne::Call {
            name: captures[1].to_string(),
            args,
        };
    }
    if let Some(captures) = BARE_CALL.captures(raw) {
        return ParsedOne::Call {
            name: captures[1].to_string(),
            args: Map::new(),
        };
    }
    ParsedOne::Invalid("unrecognized tool_call syntax".to_string())
}

/// 解析 `key=value` 参数；未带 `=` 的片段视为畸形，避免静默丢参。
fn split_args(body: &str) -> Result<Map<String, Value>, String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for ch in body.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                current.push(ch);
            }
            '[' | '{' | '(' => {
                depth += 1;
                current.push(ch);
            }
            ']' | '}' | ')' => {
                depth = (depth - 1).max(0);
                current.push(ch);
            }
            ',' if depth == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }

    let mut args = Map::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            return Err(format!("argument without `=`: {part}"));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(format!("argument with empty name: {part}"));
        }
        args.insert(key.to_string(), parse_value(value));
    }
    Ok(args)
}

fn parse_value(raw: &str) -> Value {
    let text = raw.trim().trim_matches('"').trim_matches('\'');
    if text.starts_with('[') && text.ends_with(']') {
        let inner = &text[1..text.len() - 1];
        let mut values = Vec::new();
        let mut current = String::new();
        let mut depth = 0i32;
        for ch in inner.chars() {
            match ch {
                '[' | '{' | '(' => {
                    depth += 1;
                    current.push(ch);
                }
                ']' | '}' | ')' => {
                    depth = (depth - 1).max(0);
                    current.push(ch);
                }
                ',' if depth == 0 => {
                    let item = current.trim();
                    if !item.is_empty() {
                        values.push(parse_value(item));
                    }
                    current.clear();
                }
                _ => current.push(ch),
            }
        }
        let item = current.trim();
        if !item.is_empty() {
            values.push(parse_value(item));
        }
        return Value::Array(values);
    }
    if text.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if text.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    if let Ok(value) = text.parse::<i64>() {
        return Value::from(value);
    }
    if let Ok(value) = text.parse::<f64>() {
        return Value::from(value);
    }
    Value::String(text.to_string())
}

enum Normalized {
    Call(ToolCall),
    Reject,
    Answer(String),
    Invalid(String),
}

fn normalize_call(
    name: &str,
    args: Map<String, Value>,
    config: &CompactToolCallConfig,
    call_index: usize,
) -> Normalized {
    let normalized_name = normalize_name(name);
    if config
        .reject_tools
        .iter()
        .any(|reject| normalize_name(reject) == normalized_name)
    {
        return Normalized::Reject;
    }
    let canonical_name = config
        .tool_aliases
        .get(&normalized_name)
        .cloned()
        .or_else(|| {
            config
                .tool_aliases
                .iter()
                .find(|(alias, _)| normalize_name(alias) == normalized_name)
                .map(|(_, canonical)| canonical.clone())
        })
        .unwrap_or_else(|| name.to_string());

    if config
        .unsupported_tools
        .iter()
        .any(|tool| normalize_name(tool) == normalized_name)
    {
        return Normalized::Answer("暂不支持该功能".to_string());
    }
    if let Some(argument) = config
        .answer_tools
        .get(&normalized_name)
        .or_else(|| config.answer_tools.get(&normalize_name(&canonical_name)))
    {
        return Normalized::Answer(
            args.get(argument)
                .map(value_to_text)
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "暂不支持该功能".to_string()),
        );
    }

    if let Some(allowed) = &config.allowed_tools {
        if !allowed.contains(&canonical_name) {
            return Normalized::Invalid(format!("tool `{name}` is not allowed"));
        }
    }

    let mut canonical_args = Map::new();
    for (key, value) in args {
        let normalized_key = normalize_argument(&key);
        let canonical_key = config
            .argument_aliases
            .get(&normalized_key)
            .cloned()
            .or_else(|| {
                config
                    .argument_aliases
                    .iter()
                    .find(|(alias, _)| normalize_argument(alias) == normalized_key)
                    .map(|(_, canonical)| canonical.clone())
            })
            .unwrap_or(key);
        canonical_args.insert(canonical_key, value);
    }
    let args_json = Value::Object(canonical_args).to_string();
    let mut call = ToolCall::new(
        &format!("voice-tool-{call_index}"),
        &canonical_name,
        &args_json,
    );
    call.index = Some(call_index as u32);
    Normalized::Call(call)
}

fn value_to_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn normalize_argument(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

/// 音频历史与文本续推使用同一种紧凑格式。参数为空时也保留成对的括号。
pub(super) fn format_compact_tool_calls(calls: &[ToolCall]) -> String {
    calls
        .iter()
        .map(|call| {
            let args = match serde_json::from_str::<Map<String, Value>>(&call.arguments) {
                Ok(fields) => fields
                    .iter()
                    .map(|(key, value)| {
                        let text = match value {
                            Value::String(s)
                                if SIMPLE_VALUE.is_match(s)
                                    && !matches!(
                                        s.to_ascii_lowercase().as_str(),
                                        "true" | "false" | "null"
                                    ) =>
                            {
                                s.clone()
                            }
                            value => value.to_string(),
                        };
                        format!("{key}={text}")
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                Err(_) => call.arguments.trim().to_owned(),
            };
            format!("<tool_call>{}({args})</tool_call>", call.name)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_history_and_follow_up_use_paired_parentheses_and_quoted_values() {
        let calls = [
            ToolCall::new("a", "readState", "{}"),
            ToolCall::new("b", "lookup", r#"{"target":"frontLeft"}"#),
            ToolCall::new("c", "lookup", r#"{"value":"a, b"}"#),
        ];
        assert_eq!(
            format_compact_tool_calls(&calls),
            concat!(
                "<tool_call>readState()</tool_call>\n",
                "<tool_call>lookup(target=frontLeft)</tool_call>\n",
                "<tool_call>lookup(value=\"a, b\")</tool_call>"
            )
        );
    }

    #[test]
    fn parses_single_compact_call() {
        let parsed = parse_fc_output("<tool_call>setVolume(value=3)</tool_call>");
        assert!(parsed.errors.is_empty());
        assert_eq!(parsed.calls.len(), 1);
        assert_eq!(parsed.calls[0].name, "setVolume");
        assert_eq!(parsed.calls[0].arguments, r#"{"value":3}"#);
    }

    #[test]
    fn parses_multiple_calls() {
        let parsed = parse_fc_output(
            "<tool_call>setVolume(value=3)</tool_call>\n\
             <tool_call>setMode(mode=eco)</tool_call>",
        );
        assert!(parsed.errors.is_empty());
        assert_eq!(parsed.calls.len(), 2);
        assert_eq!(parsed.calls[0].name, "setVolume");
        assert_eq!(parsed.calls[1].name, "setMode");
        assert_eq!(parsed.calls[1].arguments, r#"{"mode":"eco"}"#);
    }

    #[test]
    fn parses_reject_variants() {
        for content in [
            "<tool_call>reject()</tool_call>",
            "<tool_call>reject)</tool_call>",
        ] {
            let parsed = parse_fc_output(content);
            assert!(parsed.is_reject(), "{content}: {parsed:?}");
        }
    }

    #[test]
    fn applies_injected_tool_and_argument_aliases() {
        let config = CompactToolCallConfig::new()
            .with_tool_aliases([("turnOn", "setPower")])
            .with_argument_aliases([("level", "value")]);
        let parser = CompactToolCallParser::new(config);
        let parsed = parser.parse("<tool_call>turnOn(level=high)</tool_call>");
        assert!(parsed.errors.is_empty(), "{parsed:?}");
        assert_eq!(parsed.calls[0].name, "setPower");
        assert_eq!(parsed.calls[0].arguments, r#"{"value":"high"}"#);
    }

    #[test]
    fn injects_reject_aliases() {
        let config = CompactToolCallConfig::new().with_reject_tools(["reject", "clarifySkip"]);
        let parser = CompactToolCallParser::new(config);
        let parsed = parser.parse("<tool_call>clarify.Skip()</tool_call>");
        assert!(parsed.is_reject(), "{parsed:?}");
    }

    #[test]
    fn allowed_tools_rejects_unknown_names() {
        let config = CompactToolCallConfig::new()
            .with_allowed_tools(["setVolume", "reject"])
            .with_reject_tools(["reject"]);
        let parser = CompactToolCallParser::new(config);
        let parsed = parser.parse("<tool_call>unknownTool(foo=1)</tool_call>");
        assert!(parsed.calls.is_empty());
        assert!(!parsed.errors.is_empty());
        assert!(matches!(parsed.into_fc_outcome(), FcOutcome::Error { .. }));
    }

    #[test]
    fn malformed_argument_is_error() {
        let parsed = parse_fc_output("<tool_call>setMode(first,second, value=0)</tool_call>");
        assert!(parsed.calls.is_empty());
        assert!(!parsed.errors.is_empty());
    }

    #[test]
    fn config_deserializes_from_camel_case_json() {
        let config: CompactToolCallConfig = serde_json::from_str(
            r#"{
                "toolAliases": {"turnOn": "setPower"},
                "argumentAliases": {"level": "value"},
                "rejectTools": ["reject", "skip"],
                "allowedTools": ["setPower"]
            }"#,
        )
        .expect("config json");
        assert!(config.reject_tools.contains("skip"));
        assert!(config.allowed_tools.as_ref().unwrap().contains("setPower"));
        let parsed =
            CompactToolCallParser::new(config).parse("<tool_call>turnOn(level=high)</tool_call>");
        assert!(parsed.errors.is_empty(), "{parsed:?}");
        assert_eq!(parsed.calls[0].name, "setPower");
        assert_eq!(parsed.calls[0].arguments, r#"{"value":"high"}"#);
    }

    #[test]
    fn answer_and_unsupported_tools() {
        let config = CompactToolCallConfig::new()
            .with_answer_tools([("clarify", "message")])
            .with_unsupported_tools(["search_car_api"]);
        let parser = CompactToolCallParser::new(config);
        let parsed = parser.parse("<tool_call>clarify(message=暂不支持该功能)</tool_call>");
        assert!(parsed.calls.is_empty(), "{parsed:?}");
        assert_eq!(
            parsed.into_fc_outcome(),
            FcOutcome::Answer {
                text: "暂不支持该功能".to_string()
            }
        );
        let parsed = parser.parse("<tool_call>search_car_api(keywords=[打开天窗])</tool_call>");
        assert_eq!(
            parsed.into_fc_outcome(),
            FcOutcome::Answer {
                text: "暂不支持该功能".to_string()
            }
        );
    }

    #[test]
    fn parses_array_argument() {
        let parsed = parse_fc_output(
            "<tool_call>setWindowPosition(position=[MainDrive,Co-pilot], value=100)</tool_call>",
        );
        assert!(parsed.errors.is_empty(), "{parsed:?}");
        assert_eq!(
            parsed.calls[0].arguments,
            r#"{"position":["MainDrive","Co-pilot"],"value":100}"#
        );
    }

    #[test]
    fn official_vehicle_config_maps_position_and_answers() {
        let config: CompactToolCallConfig = serde_json::from_str(
            r#"{
              "argumentAliases": {"position": "target"},
              "rejectTools": ["reject"],
              "answerTools": {"clarify": "message"},
              "unsupportedTools": ["search_car_api", "carStatus"],
              "allowedTools": ["setAcTemperature", "setWindowPosition",
                               "setSeatHeating", "setFanSpeed"]
            }"#,
        )
        .expect("official config");
        let parser = CompactToolCallParser::new(config);
        let parsed = parser.parse(
            "<tool_call>setWindowPosition(position=[MainDrive,Co-pilot], value=100)</tool_call>",
        );
        assert!(parsed.errors.is_empty(), "{parsed:?}");
        assert_eq!(parsed.calls[0].name, "setWindowPosition");
        assert_eq!(
            parsed.calls[0].arguments,
            r#"{"target":["MainDrive","Co-pilot"],"value":100}"#
        );
        let parsed = parser.parse("<tool_call>clarify(message=暂不支持该功能)</tool_call>");
        assert_eq!(
            parsed.into_fc_outcome(),
            FcOutcome::Answer {
                text: "暂不支持该功能".to_string()
            }
        );
        let parsed = parser.parse("<tool_call>search_car_api(keywords=[打开天窗])</tool_call>");
        assert_eq!(
            parsed.into_fc_outcome(),
            FcOutcome::Answer {
                text: "暂不支持该功能".to_string()
            }
        );
    }

    #[test]
    fn plain_text_is_answer() {
        let parsed = parse_fc_output("好的，已执行。");
        assert!(parsed.calls.is_empty());
        assert!(!parsed.is_reject());
        assert_eq!(
            parsed.into_fc_outcome(),
            FcOutcome::Answer {
                text: "好的，已执行。".to_string()
            }
        );
    }
}
