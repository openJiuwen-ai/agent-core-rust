//! Per-stream identity tracker: emit by `(stream_id, seq, apply)`, never by
//! text overlap.
//!
//! Mirrors Java `RemoteToolStreamTracker` (current seq/apply design —
//! `d6e22fb9 "identify stream chunks by seq and apply"`).
//!
//! `delta` chunks with a new seq are appended as-is (so `2005` split as
//! `2,0,0,5` stays `2005`). `snapshot` is ignored once any text has already
//! been emitted on that stream, and otherwise emitted once.

use std::collections::{HashMap, HashSet};

/// Whether a chunk carries incremental text or is an absolute snapshot.
/// Mirrors Java `RemoteToolStreamTracker.ApplyMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    Delta,
    Snapshot,
}

impl ApplyMode {
    /// Wire name (`name().toLowerCase()` in Java): `delta` / `snapshot`.
    pub fn wire_name(&self) -> &'static str {
        match self {
            ApplyMode::Delta => "delta",
            ApplyMode::Snapshot => "snapshot",
        }
    }

    /// Mirrors Java `fromWire`: null/blank/unknown → `Delta`, `snapshot`
    /// (case-insensitive) → `Snapshot`.
    pub fn from_wire(raw: Option<&str>) -> ApplyMode {
        match raw {
            Some(r) if r.trim().eq_ignore_ascii_case("snapshot") => ApplyMode::Snapshot,
            _ => ApplyMode::Delta,
        }
    }
}

/// Dedicated seq for unlabeled snapshots so they do not collide with delta
/// counters. Mirrors Java `SNAPSHOT_SEQ`.
pub const SNAPSHOT_SEQ: i64 = i64::MAX;

/// One applied chunk — mirrors Java `record AppliedChunk(String text, long
/// seq, ApplyMode apply)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedChunk {
    pub text: String,
    pub seq: i64,
    pub apply: ApplyMode,
}

impl AppliedChunk {
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

#[derive(Default)]
struct StreamState {
    seen_seq: HashSet<i64>,
    next_seq: i64,
    has_emitted: bool,
}

/// Per-stream identity tracker. Mirrors Java `RemoteToolStreamTracker`.
pub struct RemoteToolStreamTracker {
    streams: HashMap<String, StreamState>,
}

impl RemoteToolStreamTracker {
    pub fn new() -> Self {
        Self {
            streams: HashMap::new(),
        }
    }

    /// The next auto delta seq for `stream_id` (0 when absent / blank).
    /// Mirrors Java `nextSeq`.
    pub fn next_seq(&self, stream_id: &str) -> i64 {
        if stream_id.trim().is_empty() {
            return 0;
        }
        self.streams.get(stream_id).map(|s| s.next_seq).unwrap_or(0)
    }

    /// Apply one chunk under `(stream_id, seq, apply)`.
    ///
    /// Mirrors Java `apply`:
    /// - empty text → blank chunk (no state change);
    /// - blank stream id → chunk passes through unrecorded;
    /// - a repeated `seq` (already seen) → blank chunk;
    /// - `snapshot` → emit only once per stream (before any other emission),
    ///   ignored afterwards;
    /// - `delta` → record, advance `next_seq` when the seq is in
    ///   `[0, SNAPSHOT_SEQ)` and not behind, mark emitted.
    pub fn apply(
        &mut self,
        stream_id: &str,
        seq: i64,
        apply: Option<ApplyMode>,
        text: &str,
    ) -> AppliedChunk {
        let mode = apply.unwrap_or(ApplyMode::Delta);
        if text.is_empty() {
            return AppliedChunk {
                text: String::new(),
                seq,
                apply: mode,
            };
        }
        if stream_id.trim().is_empty() {
            return AppliedChunk {
                text: text.to_string(),
                seq,
                apply: mode,
            };
        }
        let state = self.streams.entry(stream_id.to_string()).or_default();
        if state.seen_seq.contains(&seq) {
            return AppliedChunk {
                text: String::new(),
                seq,
                apply: mode,
            };
        }
        state.seen_seq.insert(seq);
        if mode == ApplyMode::Snapshot {
            if state.has_emitted {
                return AppliedChunk {
                    text: String::new(),
                    seq,
                    apply: mode,
                };
            }
            state.has_emitted = true;
            return AppliedChunk {
                text: text.to_string(),
                seq,
                apply: mode,
            };
        }
        if seq >= 0 && seq < SNAPSHOT_SEQ && seq >= state.next_seq {
            state.next_seq = seq + 1;
        }
        state.has_emitted = true;
        AppliedChunk {
            text: text.to_string(),
            seq,
            apply: mode,
        }
    }

    /// Auto-seq delta — mirrors Java `applyDelta` (blank stream → raw
    /// passthrough chunk with seq `-1`).
    pub fn apply_delta(&mut self, stream_id: &str, text: &str) -> AppliedChunk {
        if stream_id.trim().is_empty() {
            return AppliedChunk {
                text: text.to_string(),
                seq: -1,
                apply: ApplyMode::Delta,
            };
        }
        let seq = self.next_seq(stream_id);
        self.apply(stream_id, seq, Some(ApplyMode::Delta), text)
    }

    /// Snapshot chunk at [`SNAPSHOT_SEQ`] — mirrors Java `applySnapshot`.
    pub fn apply_snapshot(&mut self, stream_id: &str, text: &str) -> AppliedChunk {
        self.apply(stream_id, SNAPSHOT_SEQ, Some(ApplyMode::Snapshot), text)
    }

    /// Legacy helper: unlabeled auto-seq `delta`. Does not crop or compare
    /// text. Mirrors Java `toIncrementalDelta`.
    pub fn to_incremental_delta(&mut self, tool_call_id: &str, incoming: &str) -> String {
        self.apply_delta(tool_call_id, incoming).text
    }

    /// Whether this stream has already emitted any visible text. Mirrors Java
    /// `hasAccumulated`.
    pub fn has_accumulated(&self, stream_key: &str) -> bool {
        if stream_key.trim().is_empty() {
            return false;
        }
        self.streams
            .get(stream_key)
            .map(|s| s.has_emitted)
            .unwrap_or(false)
    }

    /// Whether any track has already streamed visible text. Mirrors Java
    /// `hasAnyAccumulated`.
    pub fn has_any_accumulated(&self) -> bool {
        self.streams.values().any(|s| s.has_emitted)
    }
}

impl Default for RemoteToolStreamTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(chunk: &AppliedChunk) -> bool {
        chunk.text.is_empty()
    }

    #[test]
    fn delta_seq_monotonic_across_calls() {
        let mut t = RemoteToolStreamTracker::new();
        // "2005" split as 2,0,0,5 stays "2005" (no overlap cropping).
        let parts = ["2", "0", "0", "5"];
        let mut out = String::new();
        for (i, p) in parts.iter().enumerate() {
            let c = t.apply("s1", i as i64, Some(ApplyMode::Delta), p);
            assert!(!c.is_blank());
            out.push_str(&c.text);
        }
        assert_eq!(out, "2005");
        assert_eq!(t.next_seq("s1"), 4);
    }

    #[test]
    fn repeated_seq_is_blank() {
        let mut t = RemoteToolStreamTracker::new();
        assert!(!blank(&t.apply("s1", 1, Some(ApplyMode::Delta), "a")));
        assert!(blank(&t.apply("s1", 1, Some(ApplyMode::Delta), "a")));
    }

    #[test]
    fn snapshot_emits_once_then_ignored() {
        let mut t = RemoteToolStreamTracker::new();
        let first = t.apply_snapshot("s1", "full body");
        assert_eq!(first.text, "full body");
        assert_eq!(first.seq, SNAPSHOT_SEQ);
        assert!(blank(&t.apply_snapshot("s1", "later body")));
        assert!(t.has_accumulated("s1"));
        assert!(t.has_any_accumulated());
    }

    #[test]
    fn snapshot_after_delta_is_ignored() {
        let mut t = RemoteToolStreamTracker::new();
        t.apply_delta("s1", "inc");
        assert!(blank(&t.apply_snapshot("s1", "snap")));
    }

    #[test]
    fn blank_text_and_blank_stream_pass_through() {
        let mut t = RemoteToolStreamTracker::new();
        assert!(blank(&t.apply("s1", 0, Some(ApplyMode::Delta), "")));
        // Blank stream id: chunk passes through unrecorded.
        let c = t.apply("  ", 0, Some(ApplyMode::Delta), "raw");
        assert_eq!(c.text, "raw");
        assert!(!t.has_accumulated("  "));
    }

    #[test]
    fn apply_delta_blank_stream_uses_minus_one() {
        let mut t = RemoteToolStreamTracker::new();
        let c = t.apply_delta("  ", "x");
        assert_eq!(c.seq, -1);
        assert_eq!(c.apply, ApplyMode::Delta);
    }

    #[test]
    fn wire_names_round_trip() {
        assert_eq!(ApplyMode::Delta.wire_name(), "delta");
        assert_eq!(ApplyMode::Snapshot.wire_name(), "snapshot");
        assert_eq!(ApplyMode::from_wire(None), ApplyMode::Delta);
        assert_eq!(ApplyMode::from_wire(Some("  ")), ApplyMode::Delta);
        assert_eq!(ApplyMode::from_wire(Some("SNAPSHOT")), ApplyMode::Snapshot);
        assert_eq!(ApplyMode::from_wire(Some("snapshot")), ApplyMode::Snapshot);
        assert_eq!(ApplyMode::from_wire(Some("delta")), ApplyMode::Delta);
    }

    #[test]
    fn to_incremental_delta_is_auto_seq_alias() {
        let mut t = RemoteToolStreamTracker::new();
        assert_eq!(t.to_incremental_delta("s1", "a"), "a");
        // Replayed same seq dedups via the auto counter (new seq each call),
        // so an identical text still emits — the caller owns dedup via seq.
        assert_eq!(t.to_incremental_delta("s1", "a"), "a");
    }
}
