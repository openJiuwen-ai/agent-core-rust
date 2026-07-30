//! When barge cuts an assistant stream mid-tag, history should keep the
//! partial text but close any unfinished cockpit XML wrappers (`say` /
//! `reason` / `tool_call`) so the next turn sees well-formed markup:
//! `<say>\n…\n</say>`. Mirrors Java `InterruptedAssistantXmlCloser`.

use std::collections::HashSet;
use std::collections::VecDeque;

use regex::Regex;

const CLOSEABLE_TAGS: &[&str] = &["say", "reason", "tool_call"];

/// Appends `\n</tag>` for each unclosed closeable tag (LIFO). Already-closed
/// markup is left unchanged. Blank/null input returns empty / as-is.
pub fn close_open_tags(partial: &str) -> String {
    if partial.is_empty() {
        return String::new();
    }
    let closeable: HashSet<&'static str> = CLOSEABLE_TAGS.iter().copied().collect();
    let mut open: VecDeque<String> = VecDeque::new();

    let tag_re = Regex::new(
        r"(?is)<\s*(/?)\s*([a-z_][\w-]*)\b[^>]*(/?)\s*>",
    )
    .expect("static xml closer regex");

    for caps in tag_re.captures_iter(partial) {
        let slash = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let name_raw = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let self_close = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        let name = name_raw.to_lowercase();
        if !closeable.contains(name.as_str()) {
            continue;
        }
        if !self_close.is_empty() {
            continue;
        }
        if !slash.is_empty() {
            // closing tag
            if open.back().map(|t| t == &name).unwrap_or(false) {
                open.pop_back();
            } else if let Some(pos) = open.iter().position(|t| t == &name) {
                open.remove(pos);
            }
        } else if !name.is_empty() {
            open.push_back(name);
        }
    }

    if open.is_empty() {
        return partial.to_string();
    }

    let mut out = String::from(partial);
    while let Some(tag) = open.pop_back() {
        let closer = format!("</{tag}>");
        if ends_with_ignore_ascii_case(&out, &closer) {
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&closer);
    }
    out
}

fn ends_with_ignore_ascii_case(text: &str, suffix: &str) -> bool {
    if text.len() < suffix.len() {
        return false;
    }
    let tail = &text[text.len() - suffix.len()..];
    tail.eq_ignore_ascii_case(suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_returns_empty() {
        assert_eq!(close_open_tags(""), "");
    }

    #[test]
    fn no_open_tags_unchanged() {
        assert_eq!(close_open_tags("hello world"), "hello world");
        assert_eq!(close_open_tags("<say>ok</say>"), "<say>ok</say>");
    }

    #[test]
    fn closes_single_open_tag() {
        let out = close_open_tags("<say>partial");
        assert!(out.ends_with("</say>"));
        assert!(out.starts_with("<say>partial"));
    }

    #[test]
    fn closes_nested_open_tags_lifo() {
        let out = close_open_tags("<say>a<reason>b");
        assert!(out.ends_with("</say>"));
        // reason closed first (LIFO), then say
        let reason_idx = out.rfind("</reason>").unwrap();
        let say_idx = out.rfind("</say>").unwrap();
        assert!(reason_idx < say_idx);
    }

    #[test]
    fn ignores_non_closeable_tags() {
        let out = close_open_tags("<div>content");
        assert_eq!(out, "<div>content");
    }

    #[test]
    fn self_closing_matches_java_regex_behavior() {
        // The shared tag regex cannot distinguish self-closing `<say/>` from
        // `<say>` (group 3 is empty in both — matches Java), so `<say/>` is
        // treated as an open tag and gets closed. This mirrors the upstream
        // Java behavior; tests assert the same.
        let out = close_open_tags("<say/>text");
        assert!(out.ends_with("</say>"));
    }

    #[test]
    fn orphan_close_ignored() {
        // closing tag with no matching open - should not crash, leaves text
        assert_eq!(close_open_tags("text</say>"), "text</say>");
    }

    #[test]
    fn inserts_newline_before_closer() {
        let out = close_open_tags("<say>partial");
        assert!(out.contains("partial\n</say>"));
    }

    #[test]
    fn case_insensitive_tag_names() {
        let out = close_open_tags("<SAY>partial");
        assert!(out.ends_with("</say>"));
    }
}
