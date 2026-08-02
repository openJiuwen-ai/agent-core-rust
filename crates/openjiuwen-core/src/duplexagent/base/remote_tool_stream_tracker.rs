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
        let trimmed = incoming.trim();
        let normalized_incoming = normalize_visible_text(trimmed);
        for (key, buffer) in &self.buffers {
            if stream_key.map(|k| k == key.as_str()).unwrap_or(false) {
                continue;
            }
            let accumulated = buffer.trim();
            if accumulated.is_empty() {
                continue;
            }
            if accumulated == trimmed || same_visible_text(accumulated, trimmed) {
                return true;
            }
            if trimmed.len() > 8 && accumulated.ends_with(trimmed) {
                return true;
            }
            let normalized_accumulated = normalize_visible_text(accumulated);
            if trimmed.len() > 8 && normalized_accumulated.ends_with(&normalized_incoming) {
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
fn normalize_visible_text(text: &str) -> String {
    text.trim().chars().filter(|c| !c.is_whitespace()).collect()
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
}
