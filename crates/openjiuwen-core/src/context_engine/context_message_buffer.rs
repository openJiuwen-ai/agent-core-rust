//! Context message buffer - manages the context message list with optional
//! history tracking and size limits.
//!
//! Mirrors Java `com.openjiuwen.core.context.context.ContextMessageBuffer`
//! (167 lines), which itself mirrors Python's `context_engine/context/message_buffer.py`.
//!
//! # `ModelContext` integration (behavior-preserving)
//!
//! `ModelContext` constructs the buffer via [`ContextMessageBuffer::new`]
//! (empty, `max_buffer_size = None`, `history_messages_size = 0`). With no cap
//! and no history, the buffer is a plain `Vec<BaseMessage>` - every method
//! degenerates to raw append/replace/slice, matching the pre-refactor
//! `messages: Vec<BaseMessage>` semantics exactly. History tracking is opt-in
//! (via [`ContextMessageBuffer::from_history`]) and unused by `ModelContext`
//! today, so existing e2e behavior is unchanged.
//!
//! The java-faithful methods ([`get_back`](Self::get_back),
//! [`pop_back`](Self::pop_back), [`set_messages`](Self::set_messages),
//! [`rebuild`](Self::rebuild), [`if_need_resize`](Self::if_need_resize)) are
//! implemented for parity and future history-enabled callers; `ModelContext`
//! currently uses only the rust-friendly accessors
//! ([`messages`](Self::messages), [`add_back`](Self::add_back),
//! [`drain_front`](Self::drain_front), [`replace_all`](Self::replace_all),
//! [`clear`](Self::clear), [`size`](Self::size)).

use crate::foundation::llm::message::BaseMessage;

/// Manages the context message buffer, supporting history tracking and size
/// limits. Mirrors Java `ContextMessageBuffer`.
#[derive(Clone)]
pub struct ContextMessageBuffer {
    max_buffer_size: Option<usize>,
    context_messages: Vec<BaseMessage>,
    history_messages_size: usize,
}

impl Default for ContextMessageBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextMessageBuffer {
    /// New empty buffer with no size cap (plain-`Vec` semantics). Used by
    /// `ModelContext`; history tracking is opt-in via [`from_history`](Self::from_history).
    pub fn new() -> Self {
        Self {
            max_buffer_size: None,
            context_messages: Vec::new(),
            history_messages_size: 0,
        }
    }

    /// Build a buffer from history messages + optional cap (Java constructor
    /// `ContextMessageBuffer(historyMessages, maxBufferSize)` parity; calls
    /// [`rebuild`](Self::rebuild)).
    pub fn from_history(history: Vec<BaseMessage>, max_buffer_size: Option<usize>) -> Self {
        let mut buf = Self {
            max_buffer_size,
            context_messages: Vec::new(),
            history_messages_size: 0,
        };
        buf.rebuild(history);
        buf
    }

    /// The configured cap, if any.
    pub fn max_buffer_size(&self) -> Option<usize> {
        self.max_buffer_size
    }

    /// Effective size of the buffer (Java `size`): `min(len, max)` when a cap
    /// is set, else the raw length.
    pub fn size(&self) -> usize {
        match self.max_buffer_size {
            Some(max) => self.context_messages.len().min(max),
            None => self.context_messages.len(),
        }
    }

    /// Raw (uncapped) message count. Used by `ModelContext` for
    /// `max_context_message_num` truncation, which is independent of the
    /// buffer's own cap. Equals [`size`](Self::size) when `max_buffer_size`
    /// is `None`.
    pub fn len(&self) -> usize {
        self.context_messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.context_messages.is_empty()
    }

    /// Borrow the raw context messages (uncapped). With `max_buffer_size =
    /// None` this is the full buffer (the effective view), matching
    /// `ModelContext`'s pre-refactor `&self.messages` accessor.
    pub fn messages(&self) -> &[BaseMessage] {
        &self.context_messages
    }

    /// Current history-messages size (Java `historyMessagesSize`).
    pub fn history_messages_size(&self) -> usize {
        self.history_messages_size
    }

    /// Append messages to the back of the buffer (Java `addBack`). The buffer
    /// clones the slice into its internal `Vec`; Java takes ownership of the
    /// passed `List` (equivalent semantics - `BaseMessage` is `Clone`).
    pub fn add_back(&mut self, messages: &[BaseMessage]) {
        self.context_messages.extend_from_slice(messages);
        self.if_need_resize();
    }

    /// Get messages from the back of the buffer (Java `getBack(size, withHistory)`).
    ///
    /// - `size = None`: all available (with history) or all-minus-history
    ///   (without history).
    /// - `size = Some(n)`: the last `n` messages, bounded by the available
    ///   count (or the non-history count when `with_history = false`).
    pub fn get_back(&self, size: Option<usize>, with_history: bool) -> Vec<BaseMessage> {
        let available: Vec<BaseMessage> = match self.max_buffer_size {
            None => self.context_messages.clone(),
            Some(max) => {
                let start = self.context_messages.len().saturating_sub(max);
                self.context_messages[start..].to_vec()
            }
        };

        match size {
            None => {
                if with_history {
                    available
                } else {
                    let history_in_available = self.history_messages_size.min(available.len());
                    available[history_in_available..].to_vec()
                }
            }
            Some(size) => {
                let total_size = available.len();
                let context_size = total_size - self.history_messages_size.min(total_size);
                let effective_size = if with_history {
                    size.min(total_size)
                } else {
                    size.min(context_size)
                };
                available[total_size - effective_size..].to_vec()
            }
        }
    }

    /// Get all messages from the back (Java `getBack()` = `getBack(null, true)`).
    pub fn get_back_all(&self) -> Vec<BaseMessage> {
        self.get_back(None, true)
    }

    /// Pop messages from the back of the buffer (Java `popBack(size, withHistory)`).
    ///
    /// `size = None` pops all. When `with_history` is true and the popped count
    /// exceeds the non-history (context) portion, `history_messages_size` is
    /// reduced accordingly.
    pub fn pop_back(&mut self, size: Option<usize>, with_history: bool) -> Vec<BaseMessage> {
        let popped = self.get_back(size, with_history);
        let popped_size = popped.len();
        let context_size = self
            .context_messages
            .len()
            .saturating_sub(self.history_messages_size);
        if with_history && popped_size > context_size {
            let reduce = popped_size - context_size;
            self.history_messages_size = self.history_messages_size.saturating_sub(reduce);
        }
        let new_len = self.context_messages.len().saturating_sub(popped_size);
        self.context_messages.truncate(new_len);
        popped
    }

    /// Replace messages in the buffer (Java `setMessages`).
    ///
    /// - `with_history = true`: replace the entire buffer; reset history to 0.
    /// - `with_history = false`: keep the current history prefix, replace only
    ///   the non-history portion.
    pub fn set_messages(&mut self, messages: Vec<BaseMessage>, with_history: bool) {
        if with_history {
            self.context_messages = messages;
            self.history_messages_size = 0;
            return;
        }
        let hist_end = self.history_messages_size.min(self.context_messages.len());
        let mut new_messages: Vec<BaseMessage> = self.context_messages[..hist_end].to_vec();
        new_messages.extend(messages);
        self.context_messages = new_messages;
    }

    /// Replace all messages, resetting history (convenience for
    /// `set_messages(messages, true)`). Used by `ModelContext::set_messages`.
    pub fn replace_all(&mut self, messages: Vec<BaseMessage>) {
        self.set_messages(messages, true);
    }

    /// Drain `n` messages from the front (used by `ModelContext`
    /// `max_context_message_num` truncation, which keeps the last `cap`
    /// messages). Adjusts `history_messages_size` to stay consistent.
    pub fn drain_front(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let n = n.min(self.context_messages.len());
        self.context_messages.drain(0..n);
        self.history_messages_size = self.history_messages_size.saturating_sub(n);
    }

    /// Clear all messages + reset history (`ModelContext::clear_messages` parity).
    pub fn clear(&mut self) {
        self.context_messages.clear();
        self.history_messages_size = 0;
    }

    /// Rebuild the buffer from a new list of history messages (Java `rebuild`).
    ///
    /// With a cap, only the last `max_buffer_size` history messages are kept
    /// and `history_messages_size` is set to the kept count (capped). Without a
    /// cap, all history is kept and `history_messages_size` equals the count.
    pub fn rebuild(&mut self, history: Vec<BaseMessage>) {
        match self.max_buffer_size {
            Some(max) => {
                let start = history.len().saturating_sub(max);
                self.context_messages = history[start..].to_vec();
                self.history_messages_size = self.context_messages.len().min(max);
            }
            None => {
                self.context_messages = history;
                self.history_messages_size = self.context_messages.len();
            }
        }
    }

    /// Resize when the buffer exceeds `2 * max_buffer_size`: drop the first
    /// `max_buffer_size` messages and adjust `history_messages_size`
    /// (Java `ifNeedResize`). No-op without a cap.
    fn if_need_resize(&mut self) {
        let max = match self.max_buffer_size {
            Some(max) => max,
            None => return,
        };
        if self.context_messages.len() <= max * 2 {
            return;
        }
        // len > 2*max >= max, so drain(0..max) is in-bounds.
        self.context_messages.drain(0..max);
        if self.history_messages_size == 0 || max > self.history_messages_size {
            self.history_messages_size = 0;
            return;
        }
        self.history_messages_size -= max;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn user_msg(text: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: Value::String(text.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn texts(msgs: &[BaseMessage]) -> Vec<String> {
        msgs.iter()
            .map(|m| m.content.as_str().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn new_empty_size_zero() {
        let buf = ContextMessageBuffer::new();
        assert_eq!(buf.size(), 0);
        assert_eq!(buf.len(), 0);
        assert!(buf.is_empty());
        assert_eq!(buf.history_messages_size(), 0);
        assert!(buf.max_buffer_size().is_none());
    }

    #[test]
    fn add_back_appends_without_cap() {
        let mut buf = ContextMessageBuffer::new();
        buf.add_back(&[user_msg("a"), user_msg("b")]);
        assert_eq!(buf.size(), 2);
        assert_eq!(texts(buf.messages()), vec!["a".to_string(), "b".into()]);
    }

    #[test]
    fn drain_front_keeps_last_n() {
        let mut buf = ContextMessageBuffer::new();
        buf.add_back(&[user_msg("a"), user_msg("b"), user_msg("c"), user_msg("d")]);
        buf.drain_front(2);
        assert_eq!(buf.len(), 2);
        assert_eq!(texts(buf.messages()), vec!["c".to_string(), "d".into()]);
    }

    #[test]
    fn replace_all_resets_history() {
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("h1"), user_msg("h2")], None);
        assert_eq!(buf.history_messages_size(), 2);
        buf.replace_all(vec![user_msg("x"), user_msg("y")]);
        assert_eq!(buf.history_messages_size(), 0);
        assert_eq!(texts(buf.messages()), vec!["x".to_string(), "y".into()]);
    }

    #[test]
    fn clear_resets() {
        let mut buf = ContextMessageBuffer::from_history(vec![user_msg("h1")], None);
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.history_messages_size(), 0);
    }

    #[test]
    fn rebuild_with_cap_truncates_front_and_sets_history() {
        let buf = ContextMessageBuffer::from_history(
            vec![user_msg("a"), user_msg("b"), user_msg("c"), user_msg("d")],
            Some(2),
        );
        // Only last 2 kept; history_messages_size = min(2, 2) = 2.
        assert_eq!(texts(buf.messages()), vec!["c".to_string(), "d".into()]);
        assert_eq!(buf.history_messages_size(), 2);
        assert_eq!(buf.size(), 2);
    }

    #[test]
    fn rebuild_without_cap_keeps_all_as_history() {
        let buf = ContextMessageBuffer::from_history(vec![user_msg("a"), user_msg("b")], None);
        assert_eq!(buf.len(), 2);
        assert_eq!(buf.history_messages_size(), 2);
    }

    #[test]
    fn get_back_without_history_excludes_history_prefix() {
        // history = 2, then add 2 context messages.
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("h1"), user_msg("h2")], None);
        buf.add_back(&[user_msg("c1"), user_msg("c2")]);
        // get_back(None, false) = available minus history prefix.
        assert_eq!(
            texts(&buf.get_back(None, false)),
            vec!["c1".to_string(), "c2".into()]
        );
        // get_back(None, true) = all.
        assert_eq!(
            texts(&buf.get_back(None, true)),
            vec!["h1".to_string(), "h2".into(), "c1".into(), "c2".into()]
        );
    }

    #[test]
    fn get_back_size_with_and_without_history() {
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("h1"), user_msg("h2")], None);
        buf.add_back(&[user_msg("c1"), user_msg("c2")]);
        // Last 1 with history = "c2"; last 1 without history (context size 2) = "c2".
        assert_eq!(texts(&buf.get_back(Some(1), true)), vec!["c2".to_string()]);
        assert_eq!(texts(&buf.get_back(Some(1), false)), vec!["c2".to_string()]);
        // Last 3 with history = h2,c1,c2; without history bounded by context size 2 = c1,c2.
        assert_eq!(
            texts(&buf.get_back(Some(3), true)),
            vec!["h2".to_string(), "c1".into(), "c2".into()]
        );
        assert_eq!(
            texts(&buf.get_back(Some(3), false)),
            vec!["c1".to_string(), "c2".into()]
        );
    }

    #[test]
    fn pop_back_removes_and_returns() {
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("h1"), user_msg("h2")], None);
        buf.add_back(&[user_msg("c1"), user_msg("c2")]);
        let popped = buf.pop_back(Some(1), false);
        assert_eq!(texts(&popped), vec!["c2".to_string()]);
        assert_eq!(buf.len(), 3);
        assert_eq!(
            texts(buf.messages()),
            vec!["h1".to_string(), "h2".into(), "c1".into()]
        );
    }

    #[test]
    fn pop_back_with_history_reduces_history_size() {
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("h1"), user_msg("h2")], None);
        buf.add_back(&[user_msg("c1")]);
        // context size = 3 - 2 = 1; pop 2 with history -> pops 1 context + 1 history.
        let popped = buf.pop_back(Some(2), true);
        assert_eq!(popped.len(), 2);
        assert_eq!(buf.history_messages_size(), 1);
        assert_eq!(buf.len(), 1);
    }

    #[test]
    fn set_messages_without_history_preserves_history_prefix() {
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("h1"), user_msg("h2")], None);
        // history_messages_size = 2; replace non-history part.
        buf.set_messages(vec![user_msg("n1"), user_msg("n2")], false);
        assert_eq!(
            texts(buf.messages()),
            vec!["h1".to_string(), "h2".into(), "n1".into(), "n2".into()]
        );
        assert_eq!(buf.history_messages_size(), 2);
    }

    #[test]
    fn if_need_resize_drops_front_when_over_2x_cap() {
        let mut buf =
            ContextMessageBuffer::from_history(vec![user_msg("a"), user_msg("b")], Some(2));
        // len=2, cap=2; add 4 more -> len=6 > 2*2=4 -> drop first 2.
        buf.add_back(&[user_msg("c"), user_msg("d"), user_msg("e"), user_msg("f")]);
        assert_eq!(buf.size(), 2);
        assert_eq!(
            texts(buf.messages()),
            vec!["c".to_string(), "d".to_string(), "e".into(), "f".into()]
        );
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/context_engine/context.rs 的
// ContextMessageBuffer 部分挪入（context_engine 收私有化；迁移自 Java
// ContextMessageBufferTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    fn msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn user_msg(content: &str) -> BaseMessage {
        msg("user", content)
    }

    fn assistant_msg(content: &str) -> BaseMessage {
        msg("assistant", content)
    }

    fn contents(msgs: &[BaseMessage]) -> Vec<String> {
        msgs.iter().map(|m| m.content_str()).collect()
    }

    #[test]
    fn buffer_new_with_messages_reports_correct_size() {
        let buffer = ContextMessageBuffer::from_history(
            vec![user_msg("hello"), assistant_msg("hi")],
            None,
        );
        assert_eq!(buffer.size(), 2);
    }

    #[test]
    fn buffer_add_back_appends() {
        let mut buffer = ContextMessageBuffer::new();
        buffer.add_back(&[user_msg("hello")]);
        assert_eq!(buffer.size(), 1);
        buffer.add_back(&[assistant_msg("hi")]);
        assert_eq!(buffer.size(), 2);
    }

    #[test]
    fn buffer_get_back_returns_all_when_size_none() {
        let buffer = ContextMessageBuffer::from_history(
            vec![user_msg("a"), user_msg("b"), user_msg("c")],
            None,
        );
        assert_eq!(buffer.get_back(None, true).len(), 3);
    }

    #[test]
    fn buffer_get_back_returns_last_n_with_history() {
        let buffer = ContextMessageBuffer::from_history(
            vec![user_msg("a"), user_msg("b"), user_msg("c")],
            None,
        );
        let result = buffer.get_back(Some(2), true);
        assert_eq!(contents(&result), vec!["b".to_string(), "c".to_string()]);
    }

    #[test]
    fn buffer_pop_back_removes_last_n_with_history() {
        let mut buffer = ContextMessageBuffer::from_history(
            vec![user_msg("a"), user_msg("b"), user_msg("c")],
            None,
        );
        let popped = buffer.pop_back(Some(2), true);
        assert_eq!(popped.len(), 2);
        assert_eq!(buffer.size(), 1);
        assert_eq!(contents(&buffer.get_back_all()), vec!["a"]);
    }

    #[test]
    fn buffer_set_messages_replaces_non_history() {
        let mut buffer = ContextMessageBuffer::new();
        buffer.add_back(&[user_msg("old")]);
        buffer.set_messages(vec![user_msg("new1"), user_msg("new2")], true);
        assert_eq!(buffer.size(), 2);
        assert_eq!(
            contents(&buffer.get_back_all()),
            vec!["new1".to_string(), "new2".to_string()]
        );
    }

    #[test]
    fn buffer_respects_max_buffer_size_by_resizing() {
        let mut buffer = ContextMessageBuffer::from_history(Vec::new(), Some(3));
        buffer.add_back(&[user_msg("a"), user_msg("b"), user_msg("c")]);
        assert_eq!(buffer.size(), 3);
        buffer.add_back(&[user_msg("d")]);
        // 触发 if_need_resize，仍保持 3。
        assert_eq!(buffer.size(), 3);
    }

    #[test]
    fn buffer_rebuild_replaces_all() {
        let mut buffer = ContextMessageBuffer::from_history(
            vec![user_msg("a"), user_msg("b")],
            None,
        );
        buffer.rebuild(vec![user_msg("x"), user_msg("y"), user_msg("z")]);
        assert_eq!(buffer.size(), 3);
    }
}
