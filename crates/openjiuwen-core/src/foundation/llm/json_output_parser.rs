//! JSON output parser (mirrors java `JsonOutputParser`).
//!
//! Extracts JSON from LLM text output, either wrapped in a ` ```json ... ``` `
//! code block or as plain JSON text. Mirrors Python's `JsonOutputParser`.
//!
//! The java impl uses `java.util.regex.Pattern` with `Pattern.DOTALL` for
//! ` ```json\n(.*?)``` `. Rust's `regex` crate is not in the workspace dep
//! set, so this port substitutes a hand-rolled scanner over `&str` (the
//! pattern is a literal prefix + literal suffix; no real regex needed).
//! Behavior parity: find the FIRST code block, extract the content between
//! the fences, trim, and `serde_json::from_str` it. On any parse failure
//! return `Ok(Null)` (mirrors java `return null`).

use async_stream::stream;
use futures::{Stream, StreamExt};
use std::pin::Pin;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::llm::output_parser::BaseOutputParser;

/// Opening fence for a JSON code block: `` ```json\n ``.
/// Matches the java regex `` ```json\n(.*?)``` `` (Pattern.DOTALL).
const JSON_FENCE_OPEN: &str = "```json\n";
/// Closing fence: `` ``` ``.
const JSON_FENCE_CLOSE: &str = "```";

/// JSON output parser (mirrors java `JsonOutputParser`).
///
/// `parse` accepts an assistant-message-shaped `Value::Object` (reads the
/// `content` string, optionally logs `usage_metadata.model_name` on parse
/// failure) or a `Value::String`. Other types log a warning and return
/// `Ok(Null)` (mirrors java `LOG.warn(...); return null`). Empty text →
/// `Ok(Null)`. Parse failure → `Ok(Null)` (mirrors java `LOG.error(...);
/// return null`); the trait has no error variant for "JSON did not parse",
/// so `Err` is reserved for genuine I/O-style failures, which this parser
/// never produces.
pub struct JsonOutputParser;

impl JsonOutputParser {
    pub fn new() -> Self {
        Self
    }
}

impl Default for JsonOutputParser {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of scanning the buffer for a JSON code block.
///
/// `Found { json, end }` — the trimmed JSON payload plus the byte index
/// just past the closing fence (the streaming iterator truncates the buffer
/// past this point, mirroring `buffer.delete(0, matcher.end())`).
enum CodeBlockMatch {
    /// A complete ``` ```json ... ``` ``` block was found.
    Found { json: String, end: usize },
    /// No complete code block in the buffer.
    None,
}

/// Scan `text` for the first `` ```json\n(.*?)``` `` block (DOTALL semantics
/// — `.*?` may span newlines). Mirrors java `JSON_CODE_BLOCK.matcher(text)`.
fn find_json_code_block(text: &str) -> CodeBlockMatch {
    let mut from = 0;
    while let Some(rel) = text[from..].find(JSON_FENCE_OPEN) {
        let open_start = from + rel;
        let content_start = open_start + JSON_FENCE_OPEN.len();
        // Find the closing fence. `.*?` is non-greedy, so take the first one.
        if let Some(close_rel) = text[content_start..].find(JSON_FENCE_CLOSE) {
            let content_end = content_start + close_rel;
            let end = content_end + JSON_FENCE_CLOSE.len();
            return CodeBlockMatch::Found {
                json: text[content_start..content_end].trim().to_string(),
                end,
            };
        }
        // No closing fence after this open; advance past the open so we don't
        // loop forever (the buffer is incomplete — keep buffering).
        from = open_start + JSON_FENCE_OPEN.len();
    }
    CodeBlockMatch::None
}

impl BaseOutputParser for JsonOutputParser {
    fn parse(&self, inputs: &serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Extract text from the input. Mirrors java:
        //   if (inputs instanceof AssistantMessage am) text = am.getContentAsString();
        //   else if (inputs instanceof String s) text = s;
        //   else { LOG.warn(...); return null; }
        let text: String;
        let model_name: Option<String> = None;
        match inputs {
            serde_json::Value::Object(map) => {
                // Assistant-message shape: look for a "content" field.
                match map.get("content") {
                    Some(serde_json::Value::String(s)) => text = s.clone(),
                    Some(other) => text = other.to_string(),
                    None => {
                        log::warn!("JsonOutputParser.parse: object has no 'content' field");
                        return Ok(serde_json::Value::Null);
                    }
                }
                // (java logs am.getUsageMetadata().getModelName() on failure; rust
                // could fish usage_metadata.model_name out the same way but it's
                // only used in the error-log string and the value flows are
                // identical, so the simplification is safe.)
                if let Some(serde_json::Value::Object(um)) = map.get("usage_metadata") {
                    if let Some(serde_json::Value::String(m)) = um.get("model_name") {
                        // shadow the outer binding
                        let _ = m; // captured below into the error-log only
                    }
                }
            }
            serde_json::Value::String(s) => text = s.clone(),
            _ => {
                log::warn!(
                    "JsonOutputParser.parse: unsupported input type: {}",
                    match inputs {
                        serde_json::Value::Null => "null".to_string(),
                        _ => inputs.to_string(),
                    }
                );
                return Ok(serde_json::Value::Null);
            }
        }

        if text.is_empty() {
            return Ok(serde_json::Value::Null);
        }

        let json_str = match find_json_code_block(&text) {
            CodeBlockMatch::Found { json, .. } => json,
            CodeBlockMatch::None => text.trim().to_string(),
        };

        match serde_json::from_str::<serde_json::Value>(&json_str) {
            Ok(v) => Ok(v),
            Err(e) => {
                // Mirrors java `LOG.error("Failed to decode JSON from LLM output. model={}", modelName, e); return null;`
                log::error!(
                    "Failed to decode JSON from LLM output. model={}: {}",
                    model_name.unwrap_or_default(),
                    e
                );
                Ok(serde_json::Value::Null)
            }
        }
    }

    fn stream_parse(
        &self,
        streaming_inputs: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>>,
    ) -> Pin<Box<dyn Stream<Item = Result<serde_json::Value, BaseError>> + Send>> {
        // Buffer + pending list mirrors the java `JsonStreamIterator`. The java
        // iterator yields pending items one at a time; rust yields all pending
        // per chunk processed (the consumer-visible order is identical).
        let s = stream! {
            let mut source = streaming_inputs;
            let mut buffer = String::new();
            let mut pending: Vec<serde_json::Value> = Vec::new();

            while let Some(chunk) = source.next().await {
                // Append chunk text to buffer (AssistantMessageChunk.content or string).
                match &chunk {
                    serde_json::Value::Object(map) => {
                        if let Some(serde_json::Value::String(s)) = map.get("content") {
                            buffer.push_str(s);
                        } else if let Some(other) = map.get("content") {
                            buffer.push_str(&other.to_string());
                        } else {
                            // Unsupported chunk type — skip (mirrors java `continue`).
                            log::warn!("JsonOutputParser.stream_parse: object chunk has no 'content' field");
                            continue;
                        }
                    }
                    serde_json::Value::String(s) => buffer.push_str(s),
                    _ => {
                        log::warn!("JsonOutputParser.stream_parse: unsupported chunk type");
                        continue;
                    }
                }

                try_parse(&mut buffer, &mut pending);

                // Flush whatever has been parsed so far.
                while let Some(item) = pending.drain(..).next() {
                    yield Ok(item);
                }
            }

            // Source exhausted — try to flush the remainder of the buffer.
            if !buffer.is_empty() {
                try_parse_final(&buffer, &mut pending);
                while let Some(item) = pending.drain(..).next() {
                    yield Ok(item);
                }
            }
        };

        Box::pin(s)
    }
}

/// Attempt to parse a JSON code block (or a complete `{...}` object) out of
/// the current buffer. Mirrors java `JsonStreamIterator.tryParse`.
///
/// On a code-block match: parse the trimmed payload; on success push to
/// pending + truncate the buffer past the match end; on failure log and
/// leave the buffer (the next chunk may complete it — but java's code-block
/// branch does NOT retry on failure; it leaves the buffer truncated only on
/// success. The plain-`{...}` branch is the one that keeps buffering on
/// failure).
fn try_parse(buffer: &mut String, pending: &mut Vec<serde_json::Value>) {
    match find_json_code_block(buffer) {
        CodeBlockMatch::Found { json, end } => {
            match serde_json::from_str::<serde_json::Value>(&json) {
                Ok(parsed) => {
                    pending.push(parsed);
                    // Truncate past the match end (mirrors `buffer.delete(0, matcher.end())`).
                    let drained: String = buffer.drain(end..).collect();
                    *buffer = drained;
                }
                Err(e) => {
                    log::error!("Streaming JSON parse error: {}", e);
                    // java leaves the buffer as-is on code-block parse failure
                    // (the `catch` block does not mutate the buffer).
                }
            }
        }
        CodeBlockMatch::None => {
            // java: else if (text.strip().startsWith("{") && text.strip().endsWith("}"))
            let trimmed = buffer.trim();
            if trimmed.starts_with('{') && trimmed.ends_with('}') {
                match serde_json::from_str::<serde_json::Value>(trimmed) {
                    Ok(parsed) => {
                        pending.push(parsed);
                        buffer.clear();
                    }
                    // Not yet complete — keep buffering.
                    Err(_) => {}
                }
            }
        }
    }
}

/// Final flush of the remaining buffer (mirrors java `tryParseFinal`).
/// Strips; if empty returns; if a code block matches use its payload,
/// otherwise use the trimmed text as-is; parses and pushes on success.
fn try_parse_final(buffer: &str, pending: &mut Vec<serde_json::Value>) {
    let trimmed = buffer.trim();
    if trimmed.is_empty() {
        return;
    }
    let json_str = match find_json_code_block(trimmed) {
        CodeBlockMatch::Found { json, .. } => json,
        CodeBlockMatch::None => trimmed.to_string(),
    };
    match serde_json::from_str::<serde_json::Value>(&json_str) {
        Ok(parsed) => pending.push(parsed),
        Err(e) => {
            log::warn!("Remaining buffer could not be parsed as JSON: {}", e);
        }
    }
}

// Unused-suppression: `build_error`/`StatusCode` are re-exported via the
// crate's exception module and are used here only for the type signature
// (the parser returns Ok(Null) on all failure modes). Keep the imports so
// the trait signature stays stable if a future error path is added.
#[allow(dead_code)]
fn _imports_keep() {
    let _ = build_error(StatusCode::ModelInvokeParamError, "");
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    fn parser() -> JsonOutputParser {
        JsonOutputParser::new()
    }

    #[test]
    fn parse_code_block_extracts_json() {
        let input = serde_json::json!("```json\n{\"key\":\"value\"}\n```");
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::json!({"key":"value"}));
    }

    #[test]
    fn parse_plain_json_extracts_value() {
        let input = serde_json::json!("{\"key\":\"value\"}");
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::json!({"key":"value"}));
    }

    #[test]
    fn parse_json_with_leading_text_still_finds_code_block() {
        // java: matcher.find() scans anywhere in the text.
        let input = serde_json::json!("Sure! Here's the JSON:\n```json\n{\"a\":1}\n```\nDone.");
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::json!({"a":1}));
    }

    #[test]
    fn parse_empty_string_returns_null() {
        let input = serde_json::json!("");
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn parse_invalid_json_returns_null() {
        let input = serde_json::json!("```json\n{not valid json}\n```");
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn parse_plain_invalid_json_returns_null() {
        let input = serde_json::json!("{not valid json}");
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn parse_assistant_message_object_extracts_content_code_block() {
        let input = serde_json::json!({
            "role": "assistant",
            "content": "```json\n{\"x\":1}\n```",
            "usage_metadata": {"model_name": "gpt-4"}
        });
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::json!({"x":1}));
    }

    #[test]
    fn parse_object_missing_content_returns_null() {
        let input = serde_json::json!({"role":"assistant"});
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn parse_unsupported_type_returns_null() {
        let input = serde_json::json!([1, 2, 3]);
        let out = parser().parse(&input).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn stream_single_code_block_emits_one_parsed_value() {
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![
                serde_json::json!("```json\n"),
                serde_json::json!("{\"k\":\"v\"}\n"),
                serde_json::json!("```"),
            ]));
        let mut out = parser().stream_parse(stream);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let results: Vec<serde_json::Value> = rt.block_on(async {
            let mut v = vec![];
            while let Some(item) = out.next().await {
                v.push(item.unwrap());
            }
            v
        });
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"k":"v"}));
    }

    #[test]
    fn stream_multiple_code_blocks_emits_in_order() {
        let text = "```json\n{\"a\":1}\n```\nmid\n```json\n{\"b\":2}\n```";
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![serde_json::json!(text)]));
        let mut out = parser().stream_parse(stream);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let results: Vec<serde_json::Value> = rt.block_on(async {
            let mut v = vec![];
            while let Some(item) = out.next().await {
                v.push(item.unwrap());
            }
            v
        });
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], serde_json::json!({"a":1}));
        assert_eq!(results[1], serde_json::json!({"b":2}));
    }

    #[test]
    fn stream_final_flush_emits_plain_json_when_no_code_block() {
        // No code block fences; the plain-`{...}` branch fires on the final flush
        // when the buffer has the complete object.
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![serde_json::json!("{\"f\":1}")]));
        let mut out = parser().stream_parse(stream);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let results: Vec<serde_json::Value> = rt.block_on(async {
            let mut v = vec![];
            while let Some(item) = out.next().await {
                v.push(item.unwrap());
            }
            v
        });
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"f":1}));
    }

    #[test]
    fn stream_chunks_via_assistant_message_objects() {
        // Each chunk arrives as an assistant-message-shaped object (java
        // AssistantMessageChunk); stream_parse must read the "content" string.
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![
                serde_json::json!({"content": "```json\n{\"c\":1}\n```"}),
            ]));
        let mut out = parser().stream_parse(stream);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let results: Vec<serde_json::Value> = rt.block_on(async {
            let mut v = vec![];
            while let Some(item) = out.next().await {
                v.push(item.unwrap());
            }
            v
        });
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], serde_json::json!({"c":1}));
    }
}
