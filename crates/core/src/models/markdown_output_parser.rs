//! Markdown output parser (mirrors java `MarkdownOutputParser`).
//!
//! Extracts structured Markdown elements (headers, code blocks, inline code,
//! images, links, tables, lists) from LLM output. Mirrors Python's
//! `MarkdownOutputParser`.
//!
//! The java impl uses `java.util.regex.Pattern` for seven patterns. The
//! workspace does not depend on the `regex` crate, so this port substitutes
//! hand-rolled scanners over `&str` / `&[u8]`. Each scanner returns the
//! same `(start, end, groups)` triple the java matcher would, so the
//! [`MarkdownElement`] payloads and positional metadata match byte-for-byte.
//!
//! Behavioral parity with the java parser is verified by unit tests that
//! assert the same element shape, ordering (sorted by `start_pos`), and
//! categorized-list population.

use async_stream::stream;
use futures::{Stream, StreamExt};
use std::pin::Pin;

use crate::common::exception::{build_error, build_error_with_params, BaseError, StatusCode};
use crate::models::markdown::{MarkdownContent, MarkdownElement, MarkdownElementType};
use crate::models::output_parser::BaseOutputParser;

/// Serializing an in-memory `MarkdownContent` is deterministic: a failure here
/// is not a transient model/network condition, so it is explicitly
/// non-retriable under the W4-B default flip.
#[allow(dead_code)] // the parser itself is not wired in this crate build
fn markdown_serialization_error(error: serde_json::Error) -> BaseError {
    build_error_with_params(
        StatusCode::ModelCallFailed,
        format!("markdown serialization failed: {}", error),
        std::collections::HashMap::from([("retriable".to_string(), serde_json::json!(false))]),
    )
}

/// Markdown output parser (mirrors java `MarkdownOutputParser`).
pub struct MarkdownOutputParser;

impl MarkdownOutputParser {
    pub fn new() -> Self {
        Self
    }

    /// Parse Markdown text into a structured [`MarkdownContent`].
    /// Mirrors java `parseMarkdown(String text)`.
    fn parse_markdown(text: &str) -> MarkdownContent {
        let mut mc = MarkdownContent::new(text);
        let mut elements = Self::extract_all_elements(text);
        // java: elements.sort(comparingInt(MarkdownElement::getStartPos))
        elements.sort_by_key(|e| e.start_pos);
        mc.elements = elements;
        Self::populate_categorized_lists(&mut mc);
        mc
    }

    /// Extract every Markdown element from the text.
    /// Mirrors java `extractAllElements(String, MarkdownContent)`.
    fn extract_all_elements(text: &str) -> Vec<MarkdownElement> {
        let mut elements = Vec::new();

        Self::extract_headers(text, &mut elements);
        Self::extract_code_blocks(text, &mut elements);
        Self::extract_inline_code(text, &mut elements);
        Self::extract_images(text, &mut elements);
        Self::extract_links(text, &mut elements);
        Self::extract_multiline_elements(text, &mut elements);

        elements
    }

    /// HEADER: `(?m)^(#{1,6})\s+(.+)$` — 1..6 `#` followed by whitespace and
    /// a title, at the start of a line.
    fn extract_headers(text: &str, elements: &mut Vec<MarkdownElement>) {
        for (line_start, line) in LineIter::new(text) {
            let hashes = count_leading_char(line, '#');
            if hashes == 0 || hashes > 6 {
                continue;
            }
            // `#{1,6}\s+` — need at least one whitespace after the hashes.
            let after = &line[hashes..];
            if after
                .chars()
                .next()
                .map(|c| c.is_whitespace() && c != '\n')
                .unwrap_or(false)
            {
                // title = rest after the whitespace run, trimmed.
                let title = after.trim_start();
                let title_end = title.find(|c: char| c == '\n').unwrap_or(title.len());
                let title = title[..title_end].trim_end();
                elements.push(MarkdownElement {
                    type_: MarkdownElementType::HEADER.to_string(),
                    content: serde_json::json!({
                        "level": hashes,
                        "title": title,
                    }),
                    start_pos: line_start,
                    end_pos: line_start + line.len(),
                    raw: line.to_string(),
                });
            }
        }
    }

    /// CODE_BLOCK: `(?s)```(\w*)\n(.*?)\n``` ` — ``` ``` `` optional
    /// word-language, newline, content (DOTALL non-greedy), newline, ``` ``` ``.
    fn extract_code_blocks(text: &str, elements: &mut Vec<MarkdownElement>) {
        let bytes = text.as_bytes();
        let mut from = 0;
        while let Some(rel) = text[from..].find("```") {
            let open_start = from + rel;
            // Capture language: `\w*` up to the first '\n'.
            // `(\w*)\n` — language chars (alnum/underscore) until newline.
            let after_open = open_start + 3;
            // Find the language run: consume word chars only.
            let mut lang_end = after_open;
            while lang_end < bytes.len() && is_word_byte(bytes[lang_end]) {
                lang_end += 1;
            }
            // Must be followed by a '\n'.
            if lang_end >= bytes.len() || bytes[lang_end] != b'\n' {
                from = open_start + 1;
                continue;
            }
            let language = &text[after_open..lang_end];
            let content_start = lang_end + 1; // skip '\n'
                                              // Non-greedy: find the closing "\n```" starting from content_start.
                                              // The regex is `(.*?)\n```` so content ends at the first "\n```"
                                              // after content_start.
            let close_marker = "\n```";
            let close = match text[content_start..].find(close_marker) {
                Some(r) => content_start + r,
                None => {
                    // No closing fence — advance past this open and keep searching.
                    from = open_start + 1;
                    continue;
                }
            };
            let code = &text[content_start..close];
            let end = close + close_marker.len();
            let language = if language.is_empty() {
                "text"
            } else {
                language
            };
            elements.push(MarkdownElement {
                type_: MarkdownElementType::CODE_BLOCK.to_string(),
                content: serde_json::json!({
                    "language": language,
                    "code": code,
                }),
                start_pos: open_start,
                end_pos: end,
                raw: text[open_start..end].to_string(),
            });
            from = end;
        }
    }

    /// INLINE_CODE: `` `([^`\n]+)` `` — backtick, content (no backtick or
    /// newline), backtick.
    fn extract_inline_code(text: &str, elements: &mut Vec<MarkdownElement>) {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'`' {
                i += 1;
                continue;
            }
            let start = i;
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'`' && bytes[j] != b'\n' {
                j += 1;
            }
            // Need at least one content char + closing backtick.
            if j > i + 1 && j < bytes.len() && bytes[j] == b'`' {
                let content = &text[i + 1..j];
                elements.push(MarkdownElement {
                    type_: MarkdownElementType::INLINE_CODE.to_string(),
                    content: serde_json::json!({"code": content}),
                    start_pos: start,
                    end_pos: j + 1,
                    raw: text[start..j + 1].to_string(),
                });
                i = j + 1;
            } else {
                i = j;
            }
        }
    }

    /// IMAGE: `!\[([^\]]*)\]\(([^)]+)\)` — `![` alt `](` url `)`.
    fn extract_images(text: &str, elements: &mut Vec<MarkdownElement>) {
        let bytes = text.as_bytes();
        let mut from = 0;
        while from + 1 < bytes.len() {
            // Look for "!["
            let rel = match text[from..].find("![") {
                Some(r) => r,
                None => break,
            };
            let start = from + rel;
            let alt_start = start + 2;
            // alt = `[^\]]*` until ']'
            let alt_end_rel = match text[alt_start..].find(']') {
                Some(r) => r,
                None => break,
            };
            let alt_end = alt_start + alt_end_rel;
            let alt = &text[alt_start..alt_end];
            // Must be followed by "]("
            let link_open = alt_end + 1;
            if link_open + 1 > bytes.len() || bytes[link_open] != b'(' {
                from = alt_end;
                continue;
            }
            let url_start = link_open + 1;
            // url = `[^)]+`
            let url_end_rel = match text[url_start..].find(')') {
                Some(r) => r,
                None => break,
            };
            let url_end = url_start + url_end_rel;
            let url = &text[url_start..url_end];
            let end = url_end + 1;
            elements.push(MarkdownElement {
                type_: MarkdownElementType::IMAGE.to_string(),
                content: serde_json::json!({"alt": alt, "url": url}),
                start_pos: start,
                end_pos: end,
                raw: text[start..end].to_string(),
            });
            from = end;
        }
    }

    /// LINK: `(?<!\!)\[([^\]]+)\]\(([^)]+)\)` — `[` (NOT preceded by `!`)
    /// text `](` url `)`. The negative lookbehind excludes images.
    fn extract_links(text: &str, elements: &mut Vec<MarkdownElement>) {
        let bytes = text.as_bytes();
        let mut from = 0;
        while from < bytes.len() {
            let rel = match text[from..].find('[') {
                Some(r) => r,
                None => break,
            };
            let start = from + rel;
            // Negative lookbehind: the char before '[' must not be '!'.
            if start > 0 && bytes[start - 1] == b'!' {
                from = start + 1;
                continue;
            }
            // text = `[^\]]+` (at least one char)
            let text_start = start + 1;
            let text_end_rel = match text[text_start..].find(']') {
                Some(r) => r,
                None => break,
            };
            let text_end = text_start + text_end_rel;
            if text_end == text_start {
                // `+` requires at least one char; skip empty.
                from = text_end + 1;
                continue;
            }
            // Must be followed by "]("
            let link_open = text_end + 1;
            if link_open + 1 > bytes.len() || bytes[link_open] != b'(' {
                from = text_end;
                continue;
            }
            let url_start = link_open + 1;
            let url_end_rel = match text[url_start..].find(')') {
                Some(r) => r,
                None => break,
            };
            let url_end = url_start + url_end_rel;
            let url = &text[url_start..url_end];
            let end = url_end + 1;
            let display = &text[text_start..text_end];
            elements.push(MarkdownElement {
                type_: MarkdownElementType::LINK.to_string(),
                content: serde_json::json!({"text": display, "url": url}),
                start_pos: start,
                end_pos: end,
                raw: text[start..end].to_string(),
            });
            from = end;
        }
    }

    /// TABLE + LIST extraction via line accumulation (mirrors java
    /// `extractMultilineElements`). Table = consecutive non-empty lines
    /// containing `|`. List = consecutive lines matching unordered / ordered
    /// list patterns (blank lines continue a list).
    fn extract_multiline_elements(text: &str, elements: &mut Vec<MarkdownElement>) {
        // java: String[] lines = text.split("\\n", -1)
        // Rust's split('\n') preserves trailing empty strings exactly like
        // java's split with -1 limit, so the line list is identical.
        let mut current_pos = 0usize;
        let mut table_lines: Vec<String> = Vec::new();
        let mut list_lines: Vec<String> = Vec::new();
        let mut table_start_pos: usize = 0;
        let mut list_start_pos: usize = 0;
        let mut table_line_starts: Vec<usize> = Vec::new();

        for line in text.split('\n') {
            let line_start = current_pos;
            let line_end = current_pos + line.len();
            // currentPos = lineEndPos + 1 (consume the '\n')
            current_pos = line_end + 1;

            let is_table_line = line.contains('|') && !line.trim().is_empty();
            if is_table_line {
                if table_lines.is_empty() {
                    table_start_pos = line_start;
                }
                table_lines.push(line.to_string());
                table_line_starts.push(line_start);
            } else if !table_lines.is_empty() {
                // flush table
                let table_content = table_lines.join("\n");
                elements.push(MarkdownElement {
                    type_: MarkdownElementType::TABLE.to_string(),
                    content: serde_json::json!({"table": table_content}),
                    start_pos: table_start_pos,
                    // java: Math.max(tableStartPos, lineStartPos - 1)
                    end_pos: table_start_pos.max(line_start.saturating_sub(1)),
                    raw: table_content,
                });
                table_lines.clear();
                table_line_starts.clear();
            }

            let is_list_line = is_unordered_list(line) || is_ordered_list(line);
            if is_list_line {
                if list_lines.is_empty() {
                    list_start_pos = line_start;
                }
                list_lines.push(line.to_string());
            } else if line.trim().is_empty() && !list_lines.is_empty() {
                // blank line continues an in-progress list (java: line.isBlank() && !listLines.isEmpty())
                list_lines.push(line.to_string());
            } else if !list_lines.is_empty() {
                // flush list
                let list_content = list_lines.join("\n").trim().to_string();
                if !list_content.is_empty() {
                    elements.push(MarkdownElement {
                        type_: MarkdownElementType::LIST.to_string(),
                        content: serde_json::json!({"list": list_content}),
                        start_pos: list_start_pos,
                        end_pos: list_start_pos.max(line_start.saturating_sub(1)),
                        raw: list_content,
                    });
                }
                list_lines.clear();
            }
        }

        // EOF flushes remaining accumulators (mirrors java tail blocks).
        if !table_lines.is_empty() {
            let table_content = table_lines.join("\n");
            elements.push(MarkdownElement {
                type_: MarkdownElementType::TABLE.to_string(),
                content: serde_json::json!({"table": table_content}),
                start_pos: table_start_pos,
                end_pos: text.len(),
                raw: table_content,
            });
        }
        if !list_lines.is_empty() {
            let list_content = list_lines.join("\n").trim().to_string();
            if !list_content.is_empty() {
                elements.push(MarkdownElement {
                    type_: MarkdownElementType::LIST.to_string(),
                    content: serde_json::json!({"list": list_content}),
                    start_pos: list_start_pos,
                    end_pos: text.len(),
                    raw: list_content,
                });
            }
        }
    }

    /// Populate the per-category lists on [`MarkdownContent`] based on the
    /// `elements` vector (mirrors java `populateCategorizedLists`).
    fn populate_categorized_lists(mc: &mut MarkdownContent) {
        for el in mc.elements.clone() {
            match el.type_.as_str() {
                MarkdownElementType::HEADER => {
                    let level = get_as_string(el.content.get("level"));
                    let title = get_as_string(el.content.get("title"));
                    mc.headers.push(serde_json::json!({
                        "level": level,
                        "title": title,
                        "raw": el.raw,
                    }));
                }
                MarkdownElementType::CODE_BLOCK => {
                    let language = get_as_string(el.content.get("language"));
                    let code = get_as_string(el.content.get("code"));
                    mc.code_blocks.push(serde_json::json!({
                        "language": language,
                        "code": code,
                        "raw": el.raw,
                    }));
                }
                MarkdownElementType::INLINE_CODE => {
                    let code = get_as_string(el.content.get("code"));
                    mc.code_blocks.push(serde_json::json!({
                        "language": "inline",
                        "code": code,
                        "raw": el.raw,
                    }));
                }
                MarkdownElementType::LINK => {
                    let text = get_as_string(el.content.get("text"));
                    let url = get_as_string(el.content.get("url"));
                    mc.links.push(serde_json::json!({
                        "text": text,
                        "url": url,
                        "raw": el.raw,
                    }));
                }
                MarkdownElementType::IMAGE => {
                    let alt = get_as_string(el.content.get("alt"));
                    let url = get_as_string(el.content.get("url"));
                    mc.images.push(serde_json::json!({
                        "alt": alt,
                        "url": url,
                        "raw": el.raw,
                    }));
                }
                MarkdownElementType::TABLE => {
                    if let Some(table) = el.content.get("table") {
                        mc.tables.push(get_as_string(Some(table)));
                    }
                }
                MarkdownElementType::LIST => {
                    if let Some(list) = el.content.get("list") {
                        mc.lists.push(get_as_string(Some(list)));
                    }
                }
                _ => {}
            }
        }
    }
}

impl Default for MarkdownOutputParser {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseOutputParser for MarkdownOutputParser {
    fn parse(&self, inputs: &serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Extract text — AssistantMessage (object with "content") or string.
        let text: String;
        match inputs {
            serde_json::Value::Object(map) => match map.get("content") {
                Some(serde_json::Value::String(s)) => text = s.clone(),
                Some(other) => text = other.to_string(),
                None => {
                    log::warn!("MarkdownOutputParser.parse: object has no 'content' field");
                    return Ok(serde_json::Value::Null);
                }
            },
            serde_json::Value::String(s) => text = s.clone(),
            _ => {
                log::warn!(
                    "MarkdownOutputParser.parse: unsupported llm_output type for markdown parse: {}",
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

        let mc = Self::parse_markdown(&text);
        // java returns the MarkdownContent POJO; here we serialize it to JSON
        // so the trait's `Value` return type stays consistent.
        serde_json::to_value(mc).map_err(markdown_serialization_error)
    }

    fn stream_parse(
        &self,
        streaming_inputs: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>>,
    ) -> Pin<Box<dyn Stream<Item = Result<serde_json::Value, BaseError>> + Send>> {
        let s = stream! {
            let mut source = streaming_inputs;
            let mut buffer = String::new();
            let mut last_parsed_length: usize = 0;

            while let Some(chunk) = source.next().await {
                let text: Option<String> = match &chunk {
                    serde_json::Value::Object(map) => {
                        match map.get("content") {
                            Some(serde_json::Value::String(s)) => Some(s.clone()),
                            Some(other) => Some(other.to_string()),
                            None => None,
                        }
                    }
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => {
                        log::warn!(
                            "MarkdownOutputParser.stream_parse: unsupported chunk type"
                        );
                        None
                    }
                };
                let text = match text {
                    Some(t) if !t.is_empty() => t,
                    _ => continue,
                };
                buffer.push_str(&text);
                if buffer.len() > last_parsed_length {
                    let mc = Self::parse_markdown(&buffer);
                    match serde_json::to_value(mc) {
                        Ok(v) => yield Ok(v),
                        Err(e) => yield Err(markdown_serialization_error(e)),
                    }
                    last_parsed_length = buffer.len();
                }
            }
        };
        Box::pin(s)
    }
}

// ---- helpers ---------------------------------------------------------------

/// Iterate `(byte_offset_of_line_start, line)` over `text`'s lines (split on
/// `'\n'`). Preserves trailing empty strings exactly like java's
/// `split("\\n", -1)` — i.e. `text.split('\n')` on the rust side. Each
/// yielded `line` excludes the trailing `'\n'`.
struct LineIter<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> LineIter<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, pos: 0 }
    }
}

impl<'a> Iterator for LineIter<'a> {
    type Item = (usize, &'a str);
    fn next(&mut self) -> Option<Self::Item> {
        if self.pos > self.text.len() {
            return None;
        }
        let start = self.pos;
        // Find the next '\n' starting at self.pos.
        let end = self.text[self.pos..]
            .find('\n')
            .map(|r| self.pos + r)
            .unwrap_or(self.text.len());
        let line = &self.text[start..end];
        // Advance past the '\n' (or past end-of-string).
        self.pos = if end < self.text.len() {
            end + 1
        } else {
            end + 1
        };
        // Yield the line even if it's empty (matches split('\n') semantics).
        // But don't yield the synthetic empty after the final '\n' twice.
        if start > self.text.len() {
            return None;
        }
        Some((start, line))
    }
}

/// Count how many times `ch` occurs at the start of `line`.
fn count_leading_char(line: &str, ch: char) -> usize {
    line.chars().take_while(|c| *c == ch).count()
}

/// Match `^\s*[-*+]\s+.*$` (java UNORDERED_LIST_PATTERN).
fn is_unordered_list(line: &str) -> bool {
    let trimmed = line.trim_start();
    let first = match trimmed.chars().next() {
        Some(c) => c,
        None => return false,
    };
    if !matches!(first, '-' | '*' | '+') {
        return false;
    }
    // `\s+` — at least one whitespace after the bullet.
    let after = &trimmed[1..];
    after
        .chars()
        .next()
        .map(|c| c.is_whitespace())
        .unwrap_or(false)
}

/// Match `^\s*\d+\.\s+.*$` (java ORDERED_LIST_PATTERN).
fn is_ordered_list(line: &str) -> bool {
    let trimmed = line.trim_start();
    let digits: usize = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let after_digits = &trimmed[digits..];
    // Must start with '.' then whitespace.
    if !after_digits.starts_with('.') {
        return false;
    }
    after_digits[1..]
        .chars()
        .next()
        .map(|c| c.is_whitespace())
        .unwrap_or(false)
}

/// `is_word_byte` — `\w` ASCII subset used by the code-block language scanner
/// (`(\w*)`). Matches java's `\w` = `[a-zA-Z0-9_]` for ASCII bytes.
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Coerce a `serde_json::Value` to its `String` form the way java's
/// `String.valueOf(Object)` does (mirrors
/// `populateCategorizedLists`'s `String.valueOf(element.getContent().get(k))`).
///
/// `Value::String` → inner string (no quotes), `Number` → decimal form,
/// `Bool` → "true"/"false", `Null` → "null" (java `String.valueOf((Object)null)`),
/// other → JSON form (mirrors `.toString()` on a `LinkedHashMap`). `None`
/// (key absent) returns `"null"` too — java `getContent().get(k)` returns
/// `null` for missing keys, and `String.valueOf((Object)null)` is `"null"`.
fn get_as_string(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        Some(serde_json::Value::Null) => "null".to_string(),
        Some(other) => other.to_string(),
        None => "null".to_string(),
    }
}

// Unused-suppression: the trait signature imports are load-bearing for the
// public API even though the parser itself does not construct errors.
#[allow(dead_code)]
fn _imports_keep() {
    let _ = build_error(StatusCode::ModelInvokeParamError, "");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> MarkdownOutputParser {
        MarkdownOutputParser::new()
    }

    #[test]
    fn header_extraction_level_and_title() {
        let text = "# Title\n## Subtitle";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let headers = out["headers"].as_array().unwrap();
        assert_eq!(headers.len(), 2);
        assert_eq!(headers[0]["level"], "1");
        assert_eq!(headers[0]["title"], "Title");
        assert_eq!(headers[1]["level"], "2");
        assert_eq!(headers[1]["title"], "Subtitle");
    }

    #[test]
    fn code_block_with_language() {
        let text = "```rust\nfn main() {}\n```";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        // MarkdownContent is camelCase on the wire (serde rename_all).
        let mc: MarkdownContent = serde_json::from_value(out).unwrap();
        let fenced = mc
            .code_blocks
            .iter()
            .find(|cb| cb["language"] == "rust")
            .expect("fenced rust block present");
        assert_eq!(fenced["code"], "fn main() {}");
        assert_eq!(fenced["raw"], text);
    }

    #[test]
    fn code_block_blank_language_defaults_to_text() {
        // java: language is "" -> "text" fallback.
        let text = "```\nplain code\n```";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let mc: MarkdownContent = serde_json::from_value(out).unwrap();
        let fenced = mc
            .code_blocks
            .iter()
            .find(|cb| cb["language"] == "text")
            .expect("blank-language -> text fallback");
        assert_eq!(fenced["code"], "plain code");
    }

    #[test]
    fn inline_code_extraction() {
        let text = "Use `std::io` for IO.";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let mc: MarkdownContent = serde_json::from_value(out).unwrap();
        let inline = mc
            .code_blocks
            .iter()
            .find(|cb| cb["language"] == "inline")
            .expect("inline code entry present");
        assert_eq!(inline["code"], "std::io");
    }

    #[test]
    fn image_alt_and_url() {
        let text = "![alt text](https://img.example.com/x.png)";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let images = out["images"].as_array().unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0]["alt"], "alt text");
        assert_eq!(images[0]["url"], "https://img.example.com/x.png");
    }

    #[test]
    fn link_text_and_url_and_image_excluded_from_links() {
        // Image first, then link — LINK pattern's negative lookbehind
        // excludes the image's `[`.
        let text = "![alt](https://img.png) and [a link](https://example.com)";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let links = out["links"].as_array().unwrap();
        assert_eq!(
            links.len(),
            1,
            "image must not appear in links: {:?}",
            links
        );
        assert_eq!(links[0]["text"], "a link");
        assert_eq!(links[0]["url"], "https://example.com");
        let images = out["images"].as_array().unwrap();
        assert_eq!(images.len(), 1);
    }

    #[test]
    fn table_extraction() {
        let text = "Intro line\n| h1 | h2 |\n|---|---|\n| a | b |\nAfter";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let tables = out["tables"].as_array().unwrap();
        assert_eq!(tables.len(), 1);
        let table = tables[0].as_str().unwrap();
        assert!(table.contains("| h1 | h2 |"));
        assert!(table.contains("| a | b |"));
    }

    #[test]
    fn list_extraction_unordered() {
        let text = "Items:\n- one\n- two\n- three\nDone.";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let lists = out["lists"].as_array().unwrap();
        assert_eq!(lists.len(), 1);
        let list = lists[0].as_str().unwrap();
        assert!(list.contains("- one"));
        assert!(list.contains("- three"));
    }

    #[test]
    fn list_extraction_ordered() {
        let text = "Steps:\n1. first\n2. second\nEnd.";
        let out = parser().parse(&serde_json::json!(text)).unwrap();
        let lists = out["lists"].as_array().unwrap();
        assert_eq!(lists.len(), 1);
        let list = lists[0].as_str().unwrap();
        assert!(list.contains("1. first"));
        assert!(list.contains("2. second"));
    }

    #[test]
    fn stream_accumulates_progressively() {
        // Two chunks arrive — each yields a MarkdownContent (the latest parse).
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![
                serde_json::json!("# Title"),
                serde_json::json!("\nbody"),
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
        // Each chunk grew the buffer -> a parse yields on each iteration.
        assert_eq!(results.len(), 2);
        // After the second chunk, the header is still detected.
        let last = results.last().unwrap();
        let headers = last["headers"].as_array().unwrap();
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0]["title"], "Title");
    }

    #[test]
    fn parse_assistant_message_object_extracts_content() {
        let input = serde_json::json!({
            "role": "assistant",
            "content": "# Hello"
        });
        let out = parser().parse(&input).unwrap();
        let headers = out["headers"].as_array().unwrap();
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0]["title"], "Hello");
    }

    #[test]
    fn parse_empty_returns_null() {
        let out = parser().parse(&serde_json::json!("")).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn parse_unsupported_type_returns_null() {
        let out = parser().parse(&serde_json::json!([1, 2, 3])).unwrap();
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn elements_are_sorted_by_start_pos() {
        // Build a text where natural extraction order != start order.
        // Inline code appears at pos 0, header at pos 7.
        let text = "`code` first\n# later";
        let mc = MarkdownOutputParser::parse_markdown(text);
        let starts: Vec<usize> = mc.elements.iter().map(|e| e.start_pos).collect();
        let mut sorted = starts.clone();
        sorted.sort();
        assert_eq!(
            starts, sorted,
            "elements must be sorted by start_pos: {:?}",
            starts
        );
    }
}
