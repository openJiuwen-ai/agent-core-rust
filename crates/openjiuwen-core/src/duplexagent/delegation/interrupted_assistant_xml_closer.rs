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

    // Java's default regex classes are ASCII: `\w` = [0-9A-Za-z_], `\b` and
    // `\s` ASCII-only (NBSP is not tag whitespace, a non-ASCII name does not
    // match). Rust's are Unicode by default, so scope ASCII semantics with
    // `(?-u:...)` for `\s`/`\b` and spell the word class explicitly (a
    // pattern-global `(?-u)` is rejected because `[^>]` could match invalid
    // UTF-8 bytes). Java's `(?is)` folds case for `[a-z_]`; the explicit
    // `[A-Za-z_]` does the same.
    let tag_re = Regex::new(r"(?s)<(?-u:\s*)(/?)(?-u:\s*)([A-Za-z_][0-9A-Za-z_-]*)(?-u:\b)[^>]*(/?)(?-u:\s*)>")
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
            } else if let Some(pos) = open.iter().rposition(|t| t == &name) {
                // Java `Deque.removeFirstOccurrence` traverses head→tail; with
                // push/pop at the head the *most recently pushed* occurrence is
                // removed. The rust stack top is the back, so search from the
                // back (`rposition`) to remove the same element.
                open.remove(pos);
            }
        } else {
            // Java `else { open.push(name); }` — the regex guarantees a
            // non-empty name, so no guard is needed.
            open.push_back(name);
        }
    }

    if open.is_empty() {
        return partial.to_string();
    }

    let mut out = String::from(partial);
    while let Some(tag) = open.pop_back() {
        let closer = format!("</{tag}>");
        if ends_with_ignore_case(&out, &closer) {
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&closer);
    }
    out
}

/// Mirrors Java `endsWithIgnoreCase` (`String.equalsIgnoreCase` on the last
/// `suffix` UTF-16 units). Byte-slicing the tail would panic when the cut
/// lands inside a multi-byte char, so compare per-`char` instead. Case
/// folding mirrors Java's per-char `Character.toUpperCase`/`toLowerCase`,
/// which also maps fullwidth Latin to ASCII (`</ｓａｙ>` counts as already
/// closed); multi-char Unicode expansions (e.g. Turkish İ) are approximated.
fn ends_with_ignore_case(text: &str, suffix: &str) -> bool {
    let text_chars: Vec<char> = text.chars().collect();
    let suffix_chars: Vec<char> = suffix.chars().collect();
    if text_chars.len() < suffix_chars.len() {
        return false;
    }
    let tail = &text_chars[text_chars.len() - suffix_chars.len()..];
    tail.iter()
        .zip(&suffix_chars)
        .all(|(a, b)| chars_equal_ignore_case(*a, *b))
}

fn chars_equal_ignore_case(a: char, b: char) -> bool {
    a.eq_ignore_ascii_case(&b)
        || a.to_lowercase().eq(b.to_lowercase())
        || a.to_uppercase().eq(b.to_uppercase())
        || fold_fullwidth(a) == fold_fullwidth(b)
}

/// Java `Character.toUpperCase`/`toLowerCase` map fullwidth Latin letters
/// (U+FF21..U+FF5A) to ASCII; mirror that single mapping (fullwidth
/// punctuation has no case mapping in Java and stays distinct).
fn fold_fullwidth(c: char) -> char {
    if ('\u{FF21}'..='\u{FF3A}').contains(&c) {
        char::from_u32(c as u32 - 0xFF21 + 'A' as u32).unwrap_or(c)
    } else if ('\u{FF41}'..='\u{FF5A}').contains(&c) {
        char::from_u32(c as u32 - 0xFF41 + 'a' as u32).unwrap_or(c)
    } else {
        c
    }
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

    #[test]
    fn multibyte_tail_does_not_panic() {
        // The already-closed tail check slices the last N chars — a cut inside
        // a multi-byte char must not panic (Java slices UTF-16 units and just
        // fails the equalsIgnoreCase comparison).
        let out = close_open_tags("<say>导航😀");
        assert_eq!(out, "<say>导航😀\n</say>");
        let out = close_open_tags("<say>x</say>导航");
        assert_eq!(out, "<say>x</say>导航");
    }

    #[test]
    fn non_ascii_tag_name_not_matched() {
        // Java `\w` is ASCII: `<sayé>` is a `say` tag with `é` as content,
        // so the open tag is closed — a Unicode `\w` would have swallowed the
        // `é` into the name and ignored the tag.
        assert_eq!(close_open_tags("<sayé>"), "<sayé>\n</say>");
    }

    #[test]
    fn nbsp_is_not_tag_whitespace() {
        // Java `\s` is ASCII-only: NBSP does not separate `<` from the name,
        // so nothing matches and the text passes through unchanged.
        assert_eq!(close_open_tags("<\u{00A0}say>"), "<\u{00A0}say>");
    }

    #[test]
    fn orphan_close_removes_most_recent_occurrence() {
        // Java `removeFirstOccurrence` removes the most recently pushed
        // occurrence; the remaining stack pops reason first, then say.
        let out = close_open_tags("<say>a<say>b<reason>c</say>");
        assert_eq!(out, "<say>a<say>b<reason>c</say>\n</reason>\n</say>");
    }

    #[test]
    fn fullwidth_close_counts_as_already_closed() {
        // Java `equalsIgnoreCase` folds fullwidth Latin to ASCII.
        assert_eq!(close_open_tags("<say>x</ｓａｙ>"), "<say>x</ｓａｙ>");
    }
}
