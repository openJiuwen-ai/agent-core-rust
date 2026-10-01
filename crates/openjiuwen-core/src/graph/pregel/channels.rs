//! Pregel channels: trigger, barrier (CNF), and the manager.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.channels` (v0.1.19).
//!
//! # The CNF barrier (the reason Java is not the reference)
//!
//! Python's `BarrierChannel` takes `expected_groups: list[set[str]]` and is ready
//! when **every group** has at least one sender present — an AND-of-OR (CNF)
//! condition:
//!
//! ```text
//! [{"a"}, {"b"}]        -> a AND b
//! [{"a", "b"}]          -> a OR b
//! [{"a", "b"}, {"c"}]   -> (a OR b) AND c
//! ```
//!
//! The Java port degraded this to a flat `Set<String>` with
//! `received.equals(expected)` — which loses the OR semantics *and* changes the
//! readiness test from "each group hit" to "sets exactly equal", so mutually
//! exclusive branch predecessors would deadlock or fire early. This module
//! follows Python.
//!
//! The channel `key` is content-addressed: `"barrier:{senders}->{name}"`, where a
//! single-element group contributes its sender verbatim and a multi-element group
//! contributes `"(a|b)"`, joined by `&`. Sorting keeps the key stable regardless
//! of construction order.

use std::collections::{HashMap, HashSet};

use indexmap::IndexSet;

use super::base::{Channel, ChannelSnapshot};
use super::message::Message;
use crate::common::exception::{build_error, StatusCode};
use crate::graph::pregel::constants::END;

// ---- TriggerChannel ----

/// Fires when it holds at least one message (Python `TriggerChannel`).
///
/// "Any predecessor triggered" — the OR-join for ordinary edges.
#[derive(Clone, Debug, Default)]
pub struct TriggerChannel {
    name: String,
    messages: Vec<Message>,
}

impl TriggerChannel {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            messages: Vec::new(),
        }
    }
}

impl Channel for TriggerChannel {
    fn key(&self) -> &str {
        &self.name
    }

    fn node_name(&self) -> &str {
        &self.name
    }

    /// Python `len(self.messages) > 0`.
    fn is_ready(&self) -> bool {
        !self.messages.is_empty()
    }

    /// Python `isinstance(msg, TriggerMessage)` — non-triggers are silently
    /// rejected (return `false`, no state change).
    fn accept(&mut self, msg: &Message) -> bool {
        if msg.is_trigger() {
            self.messages.push(msg.clone());
            true
        } else {
            false
        }
    }

    /// Python `self.messages.clear()` — clears all buffered triggers.
    fn consume(&mut self) {
        self.messages.clear();
    }

    fn snapshot(&self) -> ChannelSnapshot {
        ChannelSnapshot::Trigger {
            messages: self.messages.clone(),
        }
    }

    fn restore(&mut self, snapshot: &ChannelSnapshot) {
        if let ChannelSnapshot::Trigger { messages } = snapshot {
            self.messages = messages.clone();
        }
    }

    fn clone_box(&self) -> Box<dyn Channel> {
        Box::new(self.clone())
    }
}

// ---- BarrierChannel ----

/// N→1 fan-in channel with CNF (AND-of-OR) readiness
/// (Python `BarrierChannel`).
#[derive(Clone, Debug)]
pub struct BarrierChannel {
    name: String,
    expected_groups: Vec<HashSet<String>>,
    received: HashSet<String>,
    router_key: String,
}

impl BarrierChannel {
    /// Build a barrier for `node_name` requiring every group to be hit.
    ///
    /// Python signature: `BarrierChannel(node_name, expected_groups)`.
    pub fn new(node_name: impl Into<String>, expected_groups: Vec<HashSet<String>>) -> Self {
        let name = node_name.into();
        let router_key = make_router_key(&name, &expected_groups);
        Self {
            name,
            expected_groups,
            received: HashSet::new(),
            router_key,
        }
    }

    /// The expected CNF groups (mostly for tests / introspection).
    pub fn expected_groups(&self) -> &[HashSet<String>] {
        &self.expected_groups
    }
}

/// Python `_make_router_key`. 单元素组写 sender 名，多元素组写 `(a|b)`，组间 `&`。
fn make_router_key(name: &str, groups: &[HashSet<String>]) -> String {
    let mut parts = Vec::with_capacity(groups.len());
    for group in groups {
        if group.len() == 1 {
            parts.push(group.iter().next().expect("len==1").clone());
        } else {
            let mut sorted: Vec<&String> = group.iter().collect();
            sorted.sort();
            let inner: Vec<&str> = sorted.iter().map(|s| s.as_str()).collect();
            parts.push(format!("({})", inner.join("|")));
        }
    }
    format!("barrier:{}->{}", parts.join("&"), name)
}

impl Channel for BarrierChannel {
    fn key(&self) -> &str {
        &self.router_key
    }

    fn node_name(&self) -> &str {
        &self.name
    }

    /// Python:
    /// ```python
    /// if not self.received: return False
    /// for group in self.expected_groups:
    ///     if not (group & self.received): return False
    /// return True
    /// ```
    /// Every group must intersect `received`. (Java used set equality — wrong.)
    fn is_ready(&self) -> bool {
        if self.received.is_empty() {
            return false;
        }
        self.expected_groups
            .iter()
            .all(|g| g.iter().any(|s| self.received.contains(s)))
    }

    /// Python: only `BarrierMessage` is accepted, deduplicated by sender;
    /// anything else is silently rejected.
    fn accept(&mut self, msg: &Message) -> bool {
        if let Message::Barrier { sender, .. } = msg {
            if self.received.insert(sender.clone()) {
                return true;
            }
        }
        false
    }

    fn consume(&mut self) {
        self.received.clear();
    }

    fn snapshot(&self) -> ChannelSnapshot {
        let mut received: Vec<String> = self.received.iter().cloned().collect();
        received.sort(); // deterministic snapshots
        ChannelSnapshot::Barrier { received }
    }

    fn restore(&mut self, snapshot: &ChannelSnapshot) {
        if let ChannelSnapshot::Barrier { received } = snapshot {
            self.received = received.iter().cloned().collect();
        }
    }

    fn clone_box(&self) -> Box<dyn Channel> {
        Box::new(self.clone())
    }
}

// ---- ChannelManager ----

/// Owns channels and tracks which nodes are ready
/// (Python `ChannelManager`).
pub struct ChannelManager {
    channels: Vec<Box<dyn Channel>>,
    /// Python `map_key_to_channel`: routing key -> channel index.
    map_key_to_channel: HashMap<String, usize>,
    /// Python `map_node_to_channels`: node -> channel indices, **registration
    /// order preserved** (snapshot/restore rely on the order).
    map_node_to_channels: HashMap<String, Vec<usize>>,
    /// Python `_ready_node_names` (a set). Insertion-ordered for determinism.
    ready_node_names: IndexSet<String>,
    /// Python `buffer`: messages waiting for the next flush.
    buffer: Vec<Message>,
}

impl ChannelManager {
    /// Python `__init__(channels)` — also marks already-ready channels' nodes,
    /// which is how a resumed channel set starts ready.
    pub fn new(channels: Vec<Box<dyn Channel>>) -> Self {
        let mut map_key_to_channel = HashMap::new();
        let mut map_node_to_channels: HashMap<String, Vec<usize>> = HashMap::new();
        let mut ready_node_names = IndexSet::new();

        for (idx, ch) in channels.iter().enumerate() {
            map_key_to_channel.insert(ch.key().to_string(), idx);
            map_node_to_channels
                .entry(ch.node_name().to_string())
                .or_default()
                .push(idx);
            if ch.is_ready() {
                ready_node_names.insert(ch.node_name().to_string());
            }
        }

        Self {
            channels,
            map_key_to_channel,
            map_node_to_channels,
            ready_node_names,
            buffer: Vec::new(),
        }
    }

    pub fn buffer_message(&mut self, msg: Message) {
        self.buffer.push(msg);
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// Drain the buffer into channels, then mark any node with a ready channel.
    ///
    /// Python `flush()`: a node becomes ready when **any** of its channels is
    /// ready (`any(c.is_ready() ...)`) — not all. A message whose target has no
    /// channel is an error (Python raises `ValueError`).
    pub fn flush(&mut self) -> Result<(), crate::common::exception::BaseError> {
        let buffered = std::mem::take(&mut self.buffer);
        let mut updated_nodes = IndexSet::new();

        for msg in buffered {
            let Some(&idx) = self.map_key_to_channel.get(msg.target()) else {
                return Err(build_error(
                    StatusCode::PregelGraphEdgeInvalid,
                    format!("Channel not found for target key: '{}'", msg.target()),
                ));
            };
            if self.channels[idx].accept(&msg) {
                updated_nodes.insert(self.channels[idx].node_name().to_string());
            }
        }

        for node_name in updated_nodes {
            if let Some(indices) = self.map_node_to_channels.get(&node_name) {
                if indices.iter().any(|&i| self.channels[i].is_ready()) {
                    self.ready_node_names.insert(node_name);
                }
            }
        }
        Ok(())
    }

    /// Python `get_ready_nodes()`.
    pub fn get_ready_nodes(&self) -> Vec<String> {
        self.ready_node_names.iter().cloned().collect()
    }

    /// Consume a node's ready channels and unmark it.
    ///
    /// Python `consume()`: only ready channels are consumed; unready ones keep
    /// their buffer. The channel `consume()` return value is discarded (Python's
    /// `Channel.consume() -> Any` has no reader), so this returns `()`.
    pub fn consume(&mut self, node_name: &str) {
        if let Some(indices) = self.map_node_to_channels.get(node_name) {
            for &i in indices {
                if self.channels[i].is_ready() {
                    self.channels[i].consume();
                }
            }
        }
        self.ready_node_names.shift_remove(node_name);
    }

    /// Snapshot non-empty channels, skipping [`END`] (Python `snapshot()`).
    ///
    /// Python keeps a node only when some channel state is non-empty
    /// (`state is not None and state != [] and state != {}`), and the per-node
    /// list preserves channel registration order.
    pub fn snapshot(&self) -> indexmap::IndexMap<String, Vec<ChannelSnapshot>> {
        let mut snap = indexmap::IndexMap::new();
        for (name, indices) in &self.map_node_to_channels {
            if name == END {
                continue;
            }
            let states: Vec<ChannelSnapshot> =
                indices.iter().map(|&i| self.channels[i].snapshot()).collect();
            if states.iter().any(|s| !s.is_empty()) {
                snap.insert(name.clone(), states);
            }
        }
        snap
    }

    /// Restore per-node channel state (Python `restore(snapshot)`).
    ///
    /// Python zips the node's channels against the snapshot list and only
    /// restores when the lengths are **equal** (an implicit index-alignment
    /// contract); nodes then re-enter the ready set if restoring made them ready.
    ///
    /// Divergence: Python silently writes a mismatched snapshot value into a
    /// channel (`restore` ignores type). Rust's `Channel::restore` ignores a
    /// snapshot of the wrong variant, so a corrupt/foreign snapshot leaves the
    /// channel untouched rather than corrupting it — a safer, documented
    /// divergence.
    pub fn restore(&mut self, snapshot: &indexmap::IndexMap<String, Vec<ChannelSnapshot>>) {
        for (node_name, states) in snapshot {
            let Some(indices) = self.map_node_to_channels.get(node_name) else {
                continue;
            };
            if indices.len() != states.len() {
                continue;
            }
            for (&i, state) in indices.iter().zip(states.iter()) {
                self.channels[i].restore(state);
                if self.channels[i].is_ready() {
                    self.ready_node_names.insert(node_name.clone());
                }
            }
        }
    }

    /// Read-only access for tests / the loop's error path.
    pub fn buffer(&self) -> &[Message] {
        &self.buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn groups(items: &[&[&str]]) -> Vec<HashSet<String>> {
        items
            .iter()
            .map(|g| g.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    // ---- TriggerChannel ----

    #[test]
    fn trigger_channel_reset() {
        let mut ch = TriggerChannel::new("n");
        assert!(!ch.is_ready());
        assert!(ch.accept(&Message::trigger("a", "n")));
        assert!(ch.is_ready());
        ch.consume();
        assert!(!ch.is_ready());
    }

    #[test]
    fn trigger_channel_rejects_barrier_messages() {
        let mut ch = TriggerChannel::new("n");
        assert!(!ch.accept(&Message::barrier("a", "n")));
        assert!(!ch.is_ready());
    }

    // ---- BarrierChannel CNF (Python test_barrier_cnf.py parity) ----

    #[test]
    fn backward_compatible_all_and() {
        // [{"a"}, {"b"}] -> a AND b
        let mut ch = BarrierChannel::new("t", groups(&[&["a"], &["b"]]));
        assert!(!ch.is_ready());
        ch.accept(&Message::barrier("a", "t"));
        assert!(!ch.is_ready(), "a alone must not satisfy b");
        ch.accept(&Message::barrier("b", "t"));
        assert!(ch.is_ready());
    }

    #[test]
    fn or_group_any_one_suffices() {
        // [{"a", "b"}] -> a OR b
        let mut ch = BarrierChannel::new("t", groups(&[&["a", "b"]]));
        assert!(!ch.is_ready());
        ch.accept(&Message::barrier("a", "t"));
        assert!(ch.is_ready());
    }

    #[test]
    fn cnf_mixed_or_and_and() {
        // [{"a","b"}, {"c"}] -> (a OR b) AND c
        let mut ch = BarrierChannel::new("t", groups(&[&["a", "b"], &["c"]]));
        ch.accept(&Message::barrier("a", "t"));
        assert!(!ch.is_ready(), "(a|b) hit but c missing");
        ch.accept(&Message::barrier("c", "t"));
        assert!(ch.is_ready());
    }

    #[test]
    fn cnf_or_group_alternative_path() {
        // the *other* member of the OR group also satisfies it
        let mut ch = BarrierChannel::new("t", groups(&[&["a", "b"], &["c"]]));
        ch.accept(&Message::barrier("b", "t"));
        ch.accept(&Message::barrier("c", "t"));
        assert!(ch.is_ready());
    }

    #[test]
    fn empty_received_not_ready() {
        let ch = BarrierChannel::new("t", groups(&[&["a"]]));
        assert!(!ch.is_ready());
    }

    #[test]
    fn consume_resets_state() {
        let mut ch = BarrierChannel::new("t", groups(&[&["a"], &["b"]]));
        ch.accept(&Message::barrier("a", "t"));
        ch.accept(&Message::barrier("b", "t"));
        assert!(ch.is_ready());
        ch.consume();
        assert!(!ch.is_ready());
        assert!(ch.snapshot().is_empty());
    }

    #[test]
    fn barrier_duplicate_signals() {
        let mut ch = BarrierChannel::new("t", groups(&[&["a"], &["b"]]));
        assert!(ch.accept(&Message::barrier("a", "t")));
        assert!(!ch.accept(&Message::barrier("a", "t")), "duplicate must not re-trigger");
        assert!(!ch.is_ready());
    }

    #[test]
    fn barrier_rejects_trigger_messages() {
        // non-Barrier messages are silently dropped
        let mut ch = BarrierChannel::new("t", groups(&[&["a"]]));
        assert!(!ch.accept(&Message::trigger("a", "t")));
        assert!(!ch.is_ready());
    }

    #[test]
    fn snapshot_restore_cnf() {
        let mut ch = BarrierChannel::new("t", groups(&[&["a", "b"], &["c"]]));
        ch.accept(&Message::barrier("a", "t"));
        ch.accept(&Message::barrier("c", "t"));
        let snap = ch.snapshot();
        assert!(ch.is_ready());

        let mut fresh = BarrierChannel::new("t", groups(&[&["a", "b"], &["c"]]));
        assert!(!fresh.is_ready());
        fresh.restore(&snap);
        assert!(fresh.is_ready());
    }

    // ---- router key format (content addressing) ----

    #[test]
    fn router_key_format_single_groups() {
        let ch = BarrierChannel::new("t", groups(&[&["a"], &["b"]]));
        assert_eq!(ch.key(), "barrier:a&b->t");
    }

    #[test]
    fn router_key_format_or_groups() {
        // multi-element groups are parenthesised and sorted
        let ch = BarrierChannel::new("t", groups(&[&["b", "a"]]));
        assert_eq!(ch.key(), "barrier:(a|b)->t");
    }

    #[test]
    fn router_key_format_multiple_or_groups() {
        let ch = BarrierChannel::new("t", groups(&[&["a", "b"], &["c"]]));
        assert_eq!(ch.key(), "barrier:(a|b)&c->t");
    }

    #[test]
    fn router_key_is_order_independent() {
        let a = BarrierChannel::new("t", groups(&[&["b", "a"]]));
        let b = BarrierChannel::new("t", groups(&[&["a", "b"]]));
        assert_eq!(a.key(), b.key());
    }

    // ---- ChannelManager ----

    #[test]
    fn channel_manager_flush_marks_ready_and_errors_on_unknown_target() {
        let mut mgr = ChannelManager::new(vec![Box::new(TriggerChannel::new("n"))]);
        mgr.buffer_message(Message::trigger("start", "n"));
        mgr.flush().expect("flush ok");
        assert_eq!(mgr.get_ready_nodes(), vec!["n".to_string()]);

        mgr.buffer_message(Message::trigger("start", "missing"));
        assert!(mgr.flush().is_err(), "unknown target must error");
    }

    #[test]
    fn channel_manager_consume_keeps_unready_buffers() {
        // Two channels on one node: consuming clears only the ready one.
        let mut mgr = ChannelManager::new(vec![
            Box::new(TriggerChannel::new("n")),
            Box::new(BarrierChannel::new("n", groups(&[&["x"]]))),
        ]);
        mgr.buffer_message(Message::trigger("a", "n"));
        mgr.flush().expect("flush");
        assert!(mgr.get_ready_nodes().contains(&"n".to_string()));
        mgr.consume("n");
        // trigger channel was ready -> cleared; barrier never received -> still not ready
        assert!(!mgr.get_ready_nodes().contains(&"n".to_string()));
    }

    #[test]
    fn channel_manager_snapshot_skips_end_and_empty() {
        let mut mgr = ChannelManager::new(vec![
            Box::new(TriggerChannel::new("n")),
            Box::new(TriggerChannel::new(END)),
        ]);
        // nothing buffered -> nothing to snapshot
        assert!(mgr.snapshot().is_empty());

        mgr.buffer_message(Message::trigger("a", "n"));
        mgr.buffer_message(Message::trigger("a", END));
        mgr.flush().expect("flush");
        let snap = mgr.snapshot();
        assert!(snap.contains_key("n"));
        assert!(!snap.contains_key(END), "END must be skipped");
    }

    #[test]
    fn channel_manager_snapshot_restore_roundtrip() {
        // Barrier messages are routed to the channel's content-addressed key
        // (`barrier:a&b->n`), not the node name — that is what `BarrierRouter`
        // targets. Build the channel first to learn its key.
        let g = || groups(&[&["a"], &["b"]]);
        let key = BarrierChannel::new("n", g()).key().to_string();
        assert_eq!(key, "barrier:a&b->n");

        let mut mgr = ChannelManager::new(vec![Box::new(BarrierChannel::new("n", g()))]);
        mgr.buffer_message(Message::barrier("a", &key));
        mgr.flush().expect("flush");
        let snap = mgr.snapshot();

        // fresh manager: not ready until restored
        let mut fresh = ChannelManager::new(vec![Box::new(BarrierChannel::new("n", g()))]);
        assert!(fresh.get_ready_nodes().is_empty());
        fresh.restore(&snap);
        // restoring "a" did not make it ready (b still missing), so no ready node
        assert!(fresh.get_ready_nodes().is_empty());

        // restore a complete-barrier snapshot -> node becomes ready
        let mut mgr2 = ChannelManager::new(vec![Box::new(BarrierChannel::new("n", g()))]);
        mgr2.buffer_message(Message::barrier("a", &key));
        mgr2.buffer_message(Message::barrier("b", &key));
        mgr2.flush().expect("flush");
        let full = mgr2.snapshot();
        let mut fresh2 = ChannelManager::new(vec![Box::new(BarrierChannel::new("n", g()))]);
        fresh2.restore(&full);
        assert!(fresh2.get_ready_nodes().contains(&"n".to_string()));
    }

    #[test]
    fn channel_manager_restore_skips_length_mismatch() {
        let mut mgr = ChannelManager::new(vec![Box::new(TriggerChannel::new("n"))]);
        mgr.buffer_message(Message::trigger("a", "n"));
        mgr.flush().expect("flush");

        // a snapshot claiming two channels for a one-channel node is ignored
        let mut bogus = indexmap::IndexMap::new();
        bogus.insert(
            "n".to_string(),
            vec![
                ChannelSnapshot::Trigger { messages: vec![Message::trigger("a", "n")] },
                ChannelSnapshot::Trigger { messages: vec![] },
            ],
        );
        let mut fresh = ChannelManager::new(vec![Box::new(TriggerChannel::new("n"))]);
        fresh.restore(&bogus);
        assert!(fresh.get_ready_nodes().is_empty(), "mismatch must be skipped");
        let _ = json!(null);
    }

    #[test]
    fn channel_manager_is_empty_tracks_buffer() {
        let mut mgr = ChannelManager::new(vec![Box::new(TriggerChannel::new("n"))]);
        assert!(mgr.is_empty());
        mgr.buffer_message(Message::trigger("a", "n"));
        assert!(!mgr.is_empty());
        mgr.flush().expect("flush");
        assert!(mgr.is_empty(), "flush drains the buffer");
    }
}
