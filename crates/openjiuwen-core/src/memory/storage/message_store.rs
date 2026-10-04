//! Face 6 — `foundation.store.base_message_store` as the memory subsystem
//! needs it (plan §3.2).
//!
//! `MessageManager` (`memory/manage/mem_model/message_manager.py`) is the
//! caller; it reaches four of the ABC's ten methods —
//! `add_message` (`:60`), `get_messages` (`:77`), `get_message_by_id`
//! (`:89`), `delete_messages` (`:100`). The other six are implemented by the
//! ported `SqlMessageStore` (the concrete store, `sql_message_store.py`),
//! which is why they are mirrored too: the port ships one implementation of
//! this face and it must be complete.
//!
//! # Divergences (documented)
//!
//! 1. **The store is injected.** Upstream builds a concrete store from config;
//!    here it is a `Arc<dyn MemoryMessageStore>`, and `SqlMessageStore` is this
//!    crate's one implementation, built on [`super::db_store::MemoryDbStore`].
//! 2. **`message_add` and `message_filter` become structs** ([`MessageAdd`] /
//!    [`MessageFilter`]). Upstream passes bare dicts and reads the keys it
//!    wants; a struct makes the keys the manager actually sets — `message` /
//!    `user_id` / `scope_id` / `session_id` / `timestamp`
//!    (`message_manager.py:53-58`) and the three filter keys (`:71-75`) —
//!    explicit.
//! 3. **A missing row is an error.** Upstream `get_message_by_id` raises
//!    `ValueError` when the id is unknown, which the manager turns into `None`
//!    (`message_manager.py:88-92`); the port returns the same error instead of
//!    an `Option`, so a custom implementation cannot silently change the
//!    contract.
//! 4. **The order arguments are `Option<&str>`, as `&str` upstream.** Both are
//!    required by the ABC but the one call site passes only `order_direction`
//!    (`message_manager.py:77-79`), so `order_by` is optional here and means
//!    "the store's default".

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;
use crate::models::message::BaseMessage;

// ---- MessageMetadata (base_message_store.py:12-18) ----

/// Python `MessageMetadata` (`base_message_store.py:12`) — the row's
/// bookkeeping columns, returned alongside the message body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageMetadata {
    /// `message_id`.
    pub message_id: String,
    /// `user_id`.
    pub user_id: String,
    /// `scope_id`.
    pub scope_id: String,
    /// `session_id`.
    pub session_id: String,
    /// `timestamp`.
    pub timestamp: DateTime<Utc>,
    /// `message_type`.
    pub message_type: String,
}

// ---- the add / filter shapes (message_manager.py:53-58, 71-75) ----

/// The dict `MessageManager.add` hands `add_message` (`message_manager.py:53`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageAdd {
    /// `message` — the body.
    pub message: BaseMessage,
    /// `user_id`.
    pub user_id: String,
    /// `scope_id`.
    pub scope_id: String,
    /// `session_id`, optional upstream.
    #[serde(default)]
    pub session_id: Option<String>,
    /// `timestamp`, optional upstream (the manager always sets it).
    #[serde(default)]
    pub timestamp: Option<DateTime<Utc>>,
}

/// The dict the manager hands `get_messages` / `delete_messages`
/// (`message_manager.py:71-75`, `:98-101`).
///
/// Every field is optional and an absent field means "do not filter on it" —
/// which is what upstream's `if col in t.c` / `and_(*clauses)` guards do with a
/// dict whose values may be `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageFilter {
    /// `user_id`.
    #[serde(default)]
    pub user_id: Option<String>,
    /// `scope_id`.
    #[serde(default)]
    pub scope_id: Option<String>,
    /// `session_id`.
    #[serde(default)]
    pub session_id: Option<String>,
}

// ---- the injected store ----

/// The upstream message store as `memory` uses it.
#[async_trait]
pub trait MemoryMessageStore: Send + Sync {
    /// Python `add_message` (line 27) — answers the new message id.
    async fn add_message(&self, message_add: &MessageAdd) -> Result<String, BaseError>;

    /// Python `add_messages` (line 45) — answers the new message ids.
    async fn add_messages(&self, message_adds: &[MessageAdd]) -> Result<Vec<String>, BaseError>;

    /// Python `get_message_by_id` (line 58). An unknown id is an error
    /// (divergence 3).
    async fn get_message_by_id(
        &self,
        message_id: &str,
    ) -> Result<(BaseMessage, MessageMetadata), BaseError>;

    /// Python `get_messages` (line 74).
    async fn get_messages(
        &self,
        filter: &MessageFilter,
        limit: i64,
        order_by: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<(BaseMessage, MessageMetadata)>, BaseError>;

    /// Python `update_message` (line 102) — `false` when the id is unknown.
    async fn update_message(&self, message_id: &str, content: &str) -> Result<bool, BaseError>;

    /// Python `delete_message_by_id` (line 116) — `false` when the id is
    /// unknown.
    async fn delete_message_by_id(&self, message_id: &str) -> Result<bool, BaseError>;

    /// Python `delete_messages` (line 129) — answers the row count removed.
    async fn delete_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError>;

    /// Python `count_messages` (line 142).
    async fn count_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError>;

    /// Python `get_schema_version` (line 155).
    async fn get_schema_version(&self) -> Result<Option<i64>, BaseError>;

    /// Python `set_schema_version` (line 165).
    async fn set_schema_version(&self, version: i64) -> Result<(), BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn message_filter_defaults_to_no_filter() {
        // `message_manager.py:71-75` — a `None` field means "do not filter".
        let filter: MessageFilter = serde_json::from_value(json!({})).unwrap();
        assert_eq!(filter, MessageFilter::default());
        assert!(filter.user_id.is_none() && filter.scope_id.is_none());
    }

    #[test]
    fn message_add_requires_the_manager_set_keys() {
        // `message_manager.py:53-58` always sets message / user_id / scope_id;
        // session_id and timestamp are optional.
        let add: MessageAdd = serde_json::from_value(json!({
            "message": {"role": "user", "content": "hi"},
            "user_id": "u1",
            "scope_id": "s1",
        }))
        .unwrap();
        assert_eq!(add.user_id, "u1");
        assert_eq!(add.session_id, None);
        assert_eq!(add.message.role, "user");
    }
}
