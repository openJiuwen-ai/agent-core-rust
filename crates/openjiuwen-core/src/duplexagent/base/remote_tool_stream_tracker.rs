//! Tracks per-tool-call A2A artifact text and emits only unseen suffixes.
//! Mirrors Java `RemoteToolStreamTracker`.
//!
//! Supports both incremental `artifact_update` parts and erroneous cumulative
//! replays where a later event repeats the full body.

use std::collections::HashMap;

/// Per-tool-call artifact text buffer that deduplicates incremental deltas.
pub struct RemoteToolStreamTracker {
    buffers: HashMap<String, String>,
}

impl RemoteToolStreamTracker {
    pub fn new() -> Self {
        Self {
            buffers: HashMap::new(),
        }
    }

    /// Return the unseen suffix of `incoming` for `tool_call_id`, accumulating
    /// it for future calls. Returns empty when `incoming` duplicates the
    /// accumulated text - mirrors Java `toIncrementalDelta`.
    pub fn to_incremental_delta(&mut self, tool_call_id: &str, incoming: &str) -> String {
        if incoming.is_empty() {
            return String::new();
        }
        if tool_call_id.trim().is_empty() {
            return incoming.to_string();
        }
        let buffer = self.buffers.entry(tool_call_id.to_string()).or_default();
        let accumulated = buffer.clone();
        if incoming == accumulated || same_visible_text(incoming, &accumulated) {
            return String::new();
        }
        if !accumulated.is_empty() && incoming.starts_with(&accumulated) {
            let suffix = incoming[accumulated.len()..].to_string();
            if suffix.is_empty() {
                return String::new();
            }
            buffer.push_str(&suffix);
            return suffix;
        }
        if !accumulated.is_empty() && accumulated.ends_with(incoming) {
            return String::new();
        }
        buffer.push_str(incoming);
        incoming.to_string()
    }

    /// Whether incremental text has already been accumulated for `stream_key` -
    /// mirrors Java `hasAccumulated`.
    pub fn has_accumulated(&self, stream_key: &str) -> bool {
        if stream_key.trim().is_empty() {
            return false;
        }
        self.buffers
            .get(stream_key)
            .map(|b| !b.is_empty())
            .unwrap_or(false)
    }

    /// Whether any track has already streamed visible text - mirrors Java
    /// `hasAnyAccumulated`.
    pub fn has_any_accumulated(&self) -> bool {
        self.buffers.values().any(|b| !b.is_empty())
    }

    /// Whether `incoming` duplicates text already accumulated on another track
    /// (whitespace-insensitive) - mirrors Java `matchesTextOnOtherTrack`.
    pub fn matches_text_on_other_track(&self, stream_key: Option<&str>, incoming: &str) -> bool {
        if incoming.trim().is_empty() {
            return false;
        }
        let trimmed = trim_ascii_low(incoming);
        let normalized_incoming = normalize_visible_text(trimmed);
        for (key, buffer) in &self.buffers {
            if stream_key.map(|k| k == key.as_str()).unwrap_or(false) {
                continue;
            }
            let accumulated = trim_ascii_low(buffer);
            if accumulated.is_empty() {
                continue;
            }
            if accumulated == trimmed || same_visible_text(accumulated, trimmed) {
                return true;
            }
            if trimmed.chars().count() > 8 && accumulated.ends_with(trimmed) {
                return true;
            }
            let normalized_accumulated = normalize_visible_text(accumulated);
            if trimmed.chars().count() > 8 && normalized_accumulated.ends_with(&normalized_incoming)
            {
                return true;
            }
        }
        false
    }
}

impl Default for RemoteToolStreamTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Whitespace-insensitive equality - mirrors Java `sameVisibleText`.
fn same_visible_text(left: &str, right: &str) -> bool {
    normalize_visible_text(left) == normalize_visible_text(right)
}

/// Collapse whitespace so token-boundary spacing differences do not defeat
/// dedup - mirrors Java `normalizeVisibleText` (`trim().replaceAll("\\s+","")`).
///
/// Java `\s` matches only ASCII whitespace `[ \t\n\x0B\f\r]` and `String.trim`
/// strips only `<= U+0020`, so this deliberately avoids Rust's wider
/// Unicode-whitespace classification (NBSP, full-width space, etc.).
fn normalize_visible_text(text: &str) -> String {
    trim_ascii_low(text)
        .chars()
        .filter(|c| !is_ascii_whitespace(*c))
        .collect()
}

/// Java `String.trim()` strips characters `<= U+0020` only, unlike Rust's
/// `trim()` which removes the full Unicode whitespace set. Mirrored here so
/// NBSP (U+00A0) / full-width space (U+3000) at the edges are preserved, as
/// the Java reference keeps them.
fn trim_ascii_low(text: &str) -> &str {
    text.trim_matches(|c: char| c <= '\u{0020}')
}

/// Java `\s` in `replaceAll("\\s+", "")` matches exactly the six ASCII
/// whitespace characters, not the Unicode set.
fn is_ascii_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_suffix() {
        let mut t = RemoteToolStreamTracker::new();
        assert_eq!(t.to_incremental_delta("tc1", "hello"), "hello");
        assert_eq!(t.to_incremental_delta("tc1", "hello world"), " world");
        assert_eq!(t.to_incremental_delta("tc1", "hello world"), ""); // duplicate
    }

    #[test]
    fn blank_tool_call_id_passes_through() {
        let mut t = RemoteToolStreamTracker::new();
        assert_eq!(t.to_incremental_delta("  ", "x"), "x");
    }

    #[test]
    fn has_accumulated_and_any() {
        let mut t = RemoteToolStreamTracker::new();
        assert!(!t.has_any_accumulated());
        t.to_incremental_delta("tc1", "hi");
        assert!(t.has_accumulated("tc1"));
        assert!(!t.has_accumulated("tc2"));
        assert!(t.has_any_accumulated());
    }

    #[test]
    fn matches_text_on_other_track_whitespace_insensitive() {
        let mut t = RemoteToolStreamTracker::new();
        t.to_incremental_delta("tc1", "5号座位");
        // "5 号座位" (extra space) should match the "5号座位" track
        assert!(t.matches_text_on_other_track(Some("tc2"), "5 号座位"));
        assert!(!t.matches_text_on_other_track(Some("tc1"), "5 号座位")); // same track skipped
    }

    #[test]
    fn ends_with_suffix_match() {
        let mut t = RemoteToolStreamTracker::new();
        t.to_incremental_delta("tc1", "a long preamble text here");
        // incoming is a suffix of accumulated, length > 8
        assert!(t.matches_text_on_other_track(Some("tc2"), "preamble text here"));
    }

    // --- Boundary cases mirrored from Java `RemoteToolStreamTrackerTest` ---

    #[test]
    fn passes_through_incremental_chinese_parts() {
        let mut t = RemoteToolStreamTracker::new();
        assert_eq!(t.to_incremental_delta("call-1", "您"), "您");
        assert_eq!(t.to_incremental_delta("call-1", "需要"), "需要");
        assert_eq!(t.to_incremental_delta("call-1", "导航"), "导航");
    }

    #[test]
    fn extracts_suffix_from_cumulative_chinese_replay() {
        let mut t = RemoteToolStreamTracker::new();
        assert_eq!(t.to_incremental_delta("call-1", "您"), "您");
        assert_eq!(t.to_incremental_delta("call-1", "您需要"), "需要");
        assert_eq!(t.to_incremental_delta("call-1", "您需要导航"), "导航");
    }

    #[test]
    fn drops_duplicate_full_body_chinese_replay() {
        let mut t = RemoteToolStreamTracker::new();
        let full = "您需要导航至陆家嘴，但未提供出发地。";
        assert_eq!(t.to_incremental_delta("call-1", "您"), "您");
        assert_eq!(t.to_incremental_delta("call-1", "需要"), "需要");
        assert_eq!(t.to_incremental_delta("call-1", "导航"), "导航");
        assert_eq!(
            t.to_incremental_delta("call-1", full),
            "至陆家嘴，但未提供出发地。"
        );
        assert_eq!(t.to_incremental_delta("call-1", full), "");
    }

    #[test]
    fn length_threshold_counts_chars_not_bytes() {
        // "座位号啊" is 4 chars <= 8 in Java (UTF-16 code units) and in
        // `chars().count()`, but 12 bytes in UTF-8. Byte-length counting would
        // wrongly treat it as > 8 and trigger the ends_with cross-track dedup.
        let mut t = RemoteToolStreamTracker::new();
        t.to_incremental_delta("tc1", "您的座位号啊在这里");
        assert!(!t.matches_text_on_other_track(Some("tc2"), "座位号啊"));

        // A suffix longer than 8 chars of a differently-prefixed track must
        // still match through the `ends_with` path.
        t.to_incremental_delta("tc2", "前导文本您的座位号啊在这里");
        assert!(t.matches_text_on_other_track(Some("tc3"), "您的座位号啊在这里"));
    }

    #[test]
    fn whitespace_only_duplicate_across_tracks() {
        let mut t = RemoteToolStreamTracker::new();
        // Streamed deltas often glue tokens without the space in the final
        // completion message.
        t.to_incremental_delta(
            "bec9a6c3",
            "已为您规划前往北京大学（北京市海淀区颐和园路 5号西门）的路线",
        );
        let completion = "已为您规划前往北京大学（北京市海淀区颐和园路 5 号西门）的路线";
        assert!(t.matches_text_on_other_track(Some("default"), completion));
        assert!(t.has_any_accumulated());
        assert_eq!(t.to_incremental_delta("bec9a6c3", completion), "");
    }

    #[test]
    fn nbsp_and_fullwidth_space_are_not_stripped() {
        // Java `\s` keeps NBSP (U+00A0) and full-width space (U+3000); the
        // Unicode-whitespace `is_whitespace()` predicate would strip them and
        // wrongly report a cross-track match.
        let mut t = RemoteToolStreamTracker::new();
        t.to_incremental_delta("tc1", "5\u{00A0}号");
        assert!(!t.matches_text_on_other_track(Some("tc2"), "5号"));
        t.to_incremental_delta("tc2", "5\u{3000}号");
        assert!(!t.matches_text_on_other_track(Some("tc3"), "5号"));
    }
}
