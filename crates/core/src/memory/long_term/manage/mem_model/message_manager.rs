//! `MessageManager` — the port of
//! `openjiuwen/core/memory/manage/mem_model/message_manager.py`.
//!
//! The engine stores every conversation message before extracting memory from
//! it, and reads the recent ones back to give the extractor its context
//! window. This manager is the whole of that path: the engine builds one over
//! the injected message store (`long_term_memory.py:318`) and calls the four
//! methods below from `add_messages` (`:620`), `get_recent_messages` (`:728`),
//! `get_message_by_id` (`:759`) and `delete_messages_by_user_and_scope`
//! (`:786`).
//!
//! # Divergences (documented)
//!
//! 1. **`get`'s defaults are not mirrored.** Rust has no default arguments:
//!    upstream's three optional ids become `Option<&str>` and `message_len` is
//!    required rather than defaulting to `10` (`:63`). Both upstream call sites
//!    pass all four (`long_term_memory.py:728-733`, `:1516-1521`).
//! 2. **`timestamp` defaults to `Utc::now()`.** Upstream's
//!    `default_factory=lambda: datetime.now(timezone.utc).astimezone()`
//!    (`:21`) is "now, in the local zone"; the port's timestamps are UTC
//!    throughout, and `#[serde(default)]` on the struct gives a field missing
//!    from a payload the same construction default.
//! 3. **`get_by_id` has no `None` arm.** Upstream catches `ValueError` and
//!    returns `None` (`:88-92`), but the shipped store raises a
//!    `BaseError(MEMORY_GET_MEMORY_EXECUTION_ERROR)` for an unknown id
//!    (`sql_message_store.py:110-113`), which that `except` does not match and
//!    so escapes the method — the annotated `| None` never happens. The port's
//!    face 6 contract has no `ValueError` either (a missing row is an error,
//!    `storage/message_store.rs` divergence 3), so this method returns the
//!    store's error rather than swallowing it.
//! 4. **`add` builds the `BaseMessage` field by field.** Upstream passes
//!    `content=req.content, role=req.role` (`:52`) into `foundation.llm`'s
//!    model; the port's [`BaseMessage`] has no constructor, so the body is a
//!    JSON string and an absent role becomes `""`.
//! 5. **The `store` property is mirrored without a caller.** Upstream's
//!    `store` property (`:29-30`) is the manager's only handle to the injected
//!    store; no ported call site reads it (the engine keeps its own reference,
//!    `long_term_memory.py:318`), but the manager is a public type whose
//!    dependency is otherwise unreachable.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::models::message::BaseMessage;
use crate::store::message::{BaseMessageStore, MessageAdd, MessageFilter};

/// The `memory_type` every error in this file carries (`:36`, `:42`, `:48`,
/// `:67`).
const MEMORY_TYPE: &str = "message";

// ---- MessageAddRequest (message_manager.py:15-21) ----

/// Python `MessageAddRequest` (`message_manager.py:15`) — one message to
/// store.
///
/// Every field is optional upstream, including the timestamp: a missing
/// `timestamp` takes the current time (divergence 2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageAddRequest {
    /// `user_id` — required by [`MessageManager::add`], optional on the type.
    pub user_id: Option<String>,
    /// `scope_id` — required by [`MessageManager::add`].
    pub scope_id: Option<String>,
    /// `content` — required by [`MessageManager::add`].
    pub content: Option<String>,
    /// `role`.
    pub role: Option<String>,
    /// `session_id`.
    pub session_id: Option<String>,
    /// `timestamp`, defaulting to now.
    pub timestamp: Option<DateTime<Utc>>,
}

impl Default for MessageAddRequest {
    /// The pydantic field defaults, `timestamp` included (`:16-21`).
    fn default() -> Self {
        Self {
            user_id: None,
            scope_id: None,
            content: None,
            role: None,
            session_id: None,
            timestamp: Some(Utc::now()),
        }
    }
}

// ---- MessageManager (message_manager.py:24) ----

/// Python `MessageManager` (`message_manager.py:24`).
pub struct MessageManager {
    store: Arc<dyn BaseMessageStore>,
}

impl MessageManager {
    /// `MessageManager(store)` (`:25`) — the store is injected (face 6).
    pub fn new(store: Arc<dyn BaseMessageStore>) -> Self {
        Self { store }
    }

    /// The `store` property (`:29`, divergence 5).
    pub fn store(&self) -> &Arc<dyn BaseMessageStore> {
        &self.store
    }

    /// `add` (`:32-60`) — stores the message and answers its id.
    ///
    /// The three guards run before anything is written, in upstream's order
    /// (`:33-50`).
    pub async fn add(&self, req: &MessageAddRequest) -> Result<String, BaseError> {
        let user_id = req
            .user_id
            .clone()
            .ok_or_else(|| add_error("must provide user_id for add message"))?;
        let scope_id = req
            .scope_id
            .clone()
            .ok_or_else(|| add_error("must provide scope_id for add message"))?;
        let content = req
            .content
            .clone()
            .ok_or_else(|| add_error("must provide content for add message"))?;

        // `BaseMessage(content=req.content, role=req.role)` (`:52`).
        let message = BaseMessage {
            role: req.role.clone().unwrap_or_default(),
            content: Value::String(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let message_add = MessageAdd {
            message,
            user_id,
            scope_id,
            session_id: req.session_id.clone(),
            timestamp: req.timestamp,
        };

        self.store.add_message(&message_add).await
    }

    /// `get` (`:62-85`) — the most recent `message_len` messages that match
    /// the given ids, oldest first.
    ///
    /// Upstream asks the store for a descending page and reverses it
    /// (`:77-84`); only the message and its timestamp come back, the rest of
    /// the metadata is dropped.
    pub async fn get(
        &self,
        user_id: Option<&str>,
        scope_id: Option<&str>,
        session_id: Option<&str>,
        message_len: i64,
    ) -> Result<Vec<(BaseMessage, DateTime<Utc>)>, BaseError> {
        if message_len <= 0 {
            // `:64-69`.
            return Err(get_error(
                "message length Must bigger than zero for get message",
            ));
        }

        let filter = MessageFilter {
            user_id: user_id.map(str::to_string),
            scope_id: scope_id.map(str::to_string),
            session_id: session_id.map(str::to_string),
        };

        let messages = self
            .store
            .get_messages(&filter, message_len, None, Some("desc"))
            .await?;

        Ok(messages
            .into_iter()
            .rev()
            .map(|(message, metadata)| (message, metadata.timestamp))
            .collect())
    }

    /// `get_by_id` (`:87-92`) — one message and its timestamp.
    ///
    /// An unknown id is the store's error, not `None` (divergence 3).
    pub async fn get_by_id(&self, msg_id: &str) -> Result<(BaseMessage, DateTime<Utc>), BaseError> {
        let (message, metadata) = self.store.get_message_by_id(msg_id).await?;
        Ok((message, metadata.timestamp))
    }

    /// `delete_by_user_and_scope` (`:94-101`) — whether anything was deleted.
    pub async fn delete_by_user_and_scope(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<bool, BaseError> {
        let filter = MessageFilter {
            user_id: Some(user_id.to_string()),
            scope_id: Some(scope_id.to_string()),
            session_id: None,
        };

        let count = self.store.delete_messages(&filter).await?;
        Ok(count > 0)
    }
}

/// `MEMORY_ADD_MEMORY_EXECUTION_ERROR` with `memory_type="message"`
/// (`:34-38`).
fn add_error(error_msg: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryAddMemoryExecutionError)
        .with("memory_type", Value::from(MEMORY_TYPE))
        .with("error_msg", Value::from(error_msg.into()))
        .build("add message failed")
}

/// `MEMORY_GET_MEMORY_EXECUTION_ERROR` with `memory_type="message"`
/// (`:65-69`).
fn get_error(error_msg: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryGetMemoryExecutionError)
        .with("memory_type", Value::from(MEMORY_TYPE))
        .with("error_msg", Value::from(error_msg.into()))
        .build("get message failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::InMemoryMessageStore;
    use chrono::TimeZone;
    use serde_json::json;

    fn manager() -> (MessageManager, Arc<InMemoryMessageStore>) {
        let store = Arc::new(InMemoryMessageStore::new());
        (MessageManager::new(store.clone()), store)
    }

    fn at(second: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, second).unwrap()
    }

    fn request(content: &str, at: DateTime<Utc>) -> MessageAddRequest {
        MessageAddRequest {
            user_id: Some("u1".to_string()),
            scope_id: Some("s1".to_string()),
            content: Some(content.to_string()),
            role: Some("user".to_string()),
            session_id: Some("sess1".to_string()),
            timestamp: Some(at),
        }
    }

    #[tokio::test]
    async fn the_request_defaults_its_timestamp_to_now() {
        // `:21` — `default_factory` (divergence 2).
        let empty = MessageAddRequest::default();
        assert!(empty.timestamp.is_some());
        assert!(empty.user_id.is_none());

        // ... and a payload without a timestamp gets the same default.
        let parsed: MessageAddRequest = serde_json::from_value(json!({"content": "hi"})).unwrap();
        assert!(parsed.timestamp.is_some());
    }

    #[tokio::test]
    async fn add_stores_the_message_under_all_five_fields() {
        let (manager, store) = manager();
        let id = manager.add(&request("hello", at(1))).await.expect("add");
        assert_eq!(store.len(), 1);

        let (message, timestamp) = manager.get_by_id(&id).await.expect("get");
        assert_eq!(message.role, "user");
        assert_eq!(message.content, json!("hello"));
        assert_eq!(timestamp, at(1));
    }

    #[tokio::test]
    async fn add_rejects_a_request_missing_a_required_field() {
        // `:33-50` — user_id, then scope_id, then content, all
        // MEMORY_ADD_MEMORY_EXECUTION_ERROR (158002).
        let (manager, store) = manager();

        let mut req = request("hello", at(1));
        req.user_id = None;
        let err = manager.add(&req).await.expect_err("no user_id");
        assert_eq!(err.code(), 158002);

        let mut req = request("hello", at(1));
        req.scope_id = None;
        let err = manager.add(&req).await.expect_err("no scope_id");
        assert_eq!(err.code(), 158002);

        let mut req = request("hello", at(1));
        req.content = None;
        let err = manager.add(&req).await.expect_err("no content");
        assert_eq!(err.code(), 158002);

        assert_eq!(store.len(), 0, "nothing is stored on a rejected request");
    }

    #[tokio::test]
    async fn an_absent_role_becomes_an_empty_string() {
        // `:52` — upstream passes `role=None` (divergence 4).
        let (manager, _) = manager();
        let mut req = request("hello", at(1));
        req.role = None;
        let id = manager.add(&req).await.expect("add");

        let (message, _) = manager.get_by_id(&id).await.expect("get");
        assert_eq!(message.role, "");
    }

    #[tokio::test]
    async fn get_answers_the_newest_messages_oldest_first() {
        // `:77-84` — the store pages descending, the manager reverses.
        let (manager, _) = manager();
        for second in 1..=3 {
            manager
                .add(&request(&format!("msg{second}"), at(second)))
                .await
                .expect("add");
        }

        let messages = manager
            .get(Some("u1"), Some("s1"), None, 2)
            .await
            .expect("get");
        let contents: Vec<String> = messages
            .iter()
            .map(|(message, _)| message.content_str())
            .collect();
        assert_eq!(contents, vec!["msg2".to_string(), "msg3".to_string()]);
        assert_eq!(messages[0].1, at(2), "the oldest of the page comes first");
    }

    #[tokio::test]
    async fn get_filters_by_the_ids_it_is_given() {
        let (manager, _) = manager();
        manager.add(&request("mine", at(1))).await.expect("add");

        let mut other = request("theirs", at(2));
        other.session_id = Some("sess2".to_string());
        manager.add(&other).await.expect("add");

        let filtered = manager
            .get(Some("u1"), Some("s1"), Some("sess2"), 10)
            .await
            .expect("get");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].0.content_str(), "theirs");
    }

    #[tokio::test]
    async fn get_rejects_a_non_positive_length() {
        // `:64-69` — MEMORY_GET_MEMORY_EXECUTION_ERROR (158005).
        let (manager, _) = manager();
        for length in [0, -1] {
            let err = manager
                .get(Some("u1"), Some("s1"), None, length)
                .await
                .expect_err("must reject");
            assert_eq!(err.code(), 158005);
        }
    }

    #[tokio::test]
    async fn an_unknown_id_is_the_stores_error() {
        // `:88-92` — upstream's `except ValueError` cannot fire for the shipped
        // store, which raises MEMORY_GET_MEMORY_EXECUTION_ERROR (divergence 3);
        // the manager passes that through rather than answering `None`.
        let (manager, _) = manager();
        let err = manager.get_by_id("missing").await.expect_err("no such id");
        assert_eq!(err.code(), 158005);
    }

    #[tokio::test]
    async fn delete_answers_whether_rows_went_away() {
        // `:100-101` — `count > 0`.
        let (manager, _) = manager();
        manager.add(&request("hello", at(1))).await.expect("add");

        assert!(
            manager
                .delete_by_user_and_scope("u1", "s1")
                .await
                .expect("delete")
        );
        assert!(
            !manager
                .delete_by_user_and_scope("u1", "s1")
                .await
                .expect("delete again")
        );
        assert!(
            !manager
                .delete_by_user_and_scope("other", "scope")
                .await
                .expect("nothing to delete")
        );
    }

    #[tokio::test]
    async fn the_store_handle_is_the_injected_one() {
        let (manager, store) = manager();
        let injected: Arc<dyn BaseMessageStore> = store;
        assert!(Arc::ptr_eq(manager.store(), &injected));
    }
}
