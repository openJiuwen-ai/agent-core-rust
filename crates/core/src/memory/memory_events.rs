//! Face 8 — `runner.callback.events.MemoryEvents` as an injected sink
//! (plan §3.2, §7).
//!
//! Upstream the memory engines call the process-wide callback framework:
//! `@_fw.emit_before(MemoryEvents.…)` on five entry points of
//! `long_term_memory.py` (`:550`, `:791`, `:831`, `:869`, `:964`, `:1067`) and
//! an explicit `await trigger(MemoryEvents.MEMORY_SEARCH_FINISHED, …)` after a
//! search (`:1017`, `:1132`).
//!
//! The port keeps the events and the wire names but **not** the framework: the
//! sink is an injected `Arc<dyn MemoryEventSink>`, and each entry point calls
//! it explicitly where the decorator used to sit. `memory` must not reach the
//! `runner` layer — that is layer 5 and would break the layer-2 rule
//! (assertion 10).
//!
//! # Divergences (documented)
//!
//! 1. **Injected, not global.** Upstream resolves `_fw` through
//!    `get_callback_framework()`, one process-wide instance; here the sink is
//!    held by the engine that emits, so two engines can report to different
//!    sinks (and a test can pass none).
//! 2. **No decorator.** `emit_before` wraps a call and passes its bound
//!    arguments (`pass_args=True`, `framework.py:479-508`); the port places a
//!    plain `emit` call at the same point instead. The before/after distinction
//!    survives in the event names (the four `*_ADDED` / `*_UPDATED` /
//!    `*_DELETED` / `*_SEARCH_STARTED` events fire before their operation,
//!    `*_SEARCH_FINISHED` after), not in the call shape.
//! 3. **One `emit`, no handler registry.** Upstream dispatches to handlers
//!    registered by name across the framework; the port hands the event and its
//!    payload to one sink. Registration and fan-out belong to whoever
//!    implements the sink.
//! 4. **[`MemoryEventPayload`] is dynamic.** The decorator forwards whatever
//!    arguments the decorated method took (e.g. `add_messages` gets
//!    `messages` / `agent_config` / `user_id`, `long_term_memory.py:551-556`);
//!    the explicit triggers pass their own named values (`scope_id` / `user_id`
//!    / `query` / `result_count` / `search_type`, `:1017-1019`). A JSON map
//!    keeps both shapes spokes-able without inventing a payload type per event.
//! 5. **`emit` cannot fail.** Upstream a handler's exception propagates out of
//!    `trigger`; the sibling team sink (`multi_agent_bridge.rs`) answers `()`
//!    and this one matches it — an observer must not be able to abort a memory
//!    write. A sink that needs to report trouble logs it on its own side.

use serde_json::{Map, Value};

use async_trait::async_trait;

/// The keyword payload handed to the sink — upstream's `**kwargs`.
pub type MemoryEventPayload = Map<String, Value>;

/// The five memory event names (`runner/callback/events.py:244-263`).
///
/// `EventBase.get_event(name)` prefixes the name with its scope, so the wire
/// value is `"_framework:" + name` — the same convention
/// `multi_agent_bridge::events` uses.
pub mod events {
    /// Memory add operation (before) — `MemoryEvents.MEMORY_ADDED`.
    pub const MEMORY_ADDED: &str = "_framework:memory_added";
    /// Memory search started — `MemoryEvents.MEMORY_SEARCH_STARTED`.
    pub const MEMORY_SEARCH_STARTED: &str = "_framework:memory_search_started";
    /// Memory search completed successfully — `MemoryEvents.MEMORY_SEARCH_FINISHED`.
    pub const MEMORY_SEARCH_FINISHED: &str = "_framework:memory_search_finished";
    /// Memory update operation (before) — `MemoryEvents.MEMORY_UPDATED`.
    pub const MEMORY_UPDATED: &str = "_framework:memory_updated";
    /// Memory delete operation (before) — `MemoryEvents.MEMORY_DELETED`.
    pub const MEMORY_DELETED: &str = "_framework:memory_deleted";
}

/// One of the five events, for callers that would rather name a variant than a
/// string.
///
/// The spelling is pinned to [`events`] by `event_names_mirror_python`, the
/// same way `TeamEvent` pins the team events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryEvent {
    /// `MEMORY_ADDED`.
    Added,
    /// `MEMORY_SEARCH_STARTED`.
    SearchStarted,
    /// `MEMORY_SEARCH_FINISHED`.
    SearchFinished,
    /// `MEMORY_UPDATED`.
    Updated,
    /// `MEMORY_DELETED`.
    Deleted,
}

impl MemoryEvent {
    /// The wire name — what upstream passes to `trigger`.
    pub fn as_str(&self) -> &'static str {
        match self {
            MemoryEvent::Added => events::MEMORY_ADDED,
            MemoryEvent::SearchStarted => events::MEMORY_SEARCH_STARTED,
            MemoryEvent::SearchFinished => events::MEMORY_SEARCH_FINISHED,
            MemoryEvent::Updated => events::MEMORY_UPDATED,
            MemoryEvent::Deleted => events::MEMORY_DELETED,
        }
    }
}

/// The injected event sink — the port's replacement for the callback framework
/// (divergence 1).
#[async_trait]
pub trait MemoryEventSink: Send + Sync {
    /// Report one memory event (divergence 5: cannot fail).
    async fn emit(&self, event: MemoryEvent, payload: MemoryEventPayload);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A sink that records what it was handed.
    #[derive(Default)]
    struct RecordingSink {
        seen: Mutex<Vec<(MemoryEvent, MemoryEventPayload)>>,
    }

    #[async_trait]
    impl MemoryEventSink for RecordingSink {
        async fn emit(&self, event: MemoryEvent, payload: MemoryEventPayload) {
            self.seen.lock().expect("lock").push((event, payload));
        }
    }

    #[test]
    fn event_names_mirror_python() {
        // Literal values pinned: `EventBase.get_event` = f"_framework:{name}".
        assert_eq!(MemoryEvent::Added.as_str(), events::MEMORY_ADDED);
        assert_eq!(
            events::MEMORY_ADDED,
            "_framework:memory_added",
            "must match Python MemoryEvents.MEMORY_ADDED"
        );
        assert_eq!(
            events::MEMORY_SEARCH_STARTED,
            "_framework:memory_search_started",
            "must match Python MemoryEvents.MEMORY_SEARCH_STARTED"
        );
        assert_eq!(
            events::MEMORY_SEARCH_FINISHED,
            "_framework:memory_search_finished",
            "must match Python MemoryEvents.MEMORY_SEARCH_FINISHED"
        );
        assert_eq!(
            events::MEMORY_UPDATED,
            "_framework:memory_updated",
            "must match Python MemoryEvents.MEMORY_UPDATED"
        );
        assert_eq!(
            events::MEMORY_DELETED,
            "_framework:memory_deleted",
            "must match Python MemoryEvents.MEMORY_DELETED"
        );
    }

    #[test]
    fn the_five_variants_cover_the_five_names() {
        let names: Vec<&str> = [
            MemoryEvent::Added,
            MemoryEvent::SearchStarted,
            MemoryEvent::SearchFinished,
            MemoryEvent::Updated,
            MemoryEvent::Deleted,
        ]
        .iter()
        .map(MemoryEvent::as_str)
        .collect();
        assert_eq!(
            names,
            vec![
                events::MEMORY_ADDED,
                events::MEMORY_SEARCH_STARTED,
                events::MEMORY_SEARCH_FINISHED,
                events::MEMORY_UPDATED,
                events::MEMORY_DELETED,
            ]
        );
    }

    #[tokio::test]
    async fn a_sink_can_be_used_through_the_trait_object() {
        let recording = Arc::new(RecordingSink::default());
        let sink: Arc<dyn MemoryEventSink> = recording.clone();

        // The `MEMORY_SEARCH_FINISHED` payload (`long_term_memory.py:1017-1019`).
        let mut payload = MemoryEventPayload::new();
        payload.insert("scope_id".to_string(), Value::String("s1".into()));
        payload.insert("user_id".to_string(), Value::String("u1".into()));
        payload.insert("query".to_string(), Value::String("q".into()));
        payload.insert("result_count".to_string(), Value::from(3));
        payload.insert("search_type".to_string(), Value::String("user_mem".into()));
        sink.emit(MemoryEvent::SearchFinished, payload).await;

        let seen = recording.seen.lock().expect("lock");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, MemoryEvent::SearchFinished);
        assert_eq!(seen[0].1["result_count"], Value::from(3));
        assert_eq!(seen[0].1["search_type"], Value::String("user_mem".into()));
    }
}
