//! `MemoryManager` — the port of
//! `openjiuwen/core/memory/manage/index/base_memory_manager.py`.
//!
//! The ABC the four managers in this package implement, plus the helpers they
//! share. What the engine holds, though, is the *trait object*:
//! `WriteManager` and `SearchManager` keep one `dict[str, BaseMemoryManager]`
//! keyed by memory type (`long_term_memory.py:332-338`) and dispatch through it,
//! so this file is the seam the whole write and retrieval path crosses.
//!
//! # Divergences (documented)
//!
//! 1. **The ABC is a trait, and `mem_type` is part of it.** Upstream's
//!    subclasses each set `self.mem_type` in `__init__` and the two dispatchers
//!    read it as an attribute (`write_manager.py:32`,
//!    `search_manager.py:66-69`). Rust has no attribute lookup on a trait
//!    object, so [`MemoryManager::mem_type`] declares it.
//! 2. **The six abstract methods are declared here with the port's error
//!    shapes.** Upstream declares them with `**kwargs` and untyped returns; the
//!    port fixes the signatures: a request struct where a method has four or
//!    more arguments ([`AddMemoriesRequest`], [`ManagerSearchRequest`], the
//!    crate's face convention — `MemoryIndexSearchRequest`), `Option` for the
//!    returns upstream leaves to `pass` (`update` / `delete` /
//!    `delete_by_user_id` answer `bool` in the two index-backed managers and
//!    `None` in `VariableManager`).
//! 3. **`_validate_required_params` drops its `memory_index` argument.**
//!    Upstream takes `memory_index: Any` and reports "memory_index is not
//!    initialized" when it is falsy (`:53-58`). A ported manager holds an
//!    `Arc<dyn MemoryIndex>` rather than an `Any` field, so the parameter could
//!    never be absent — and upstream's own engine refuses to build managers
//!    without one (`long_term_memory.py:290-296` raises
//!    `MEMORY_SET_CONFIG_EXECUTION_ERROR` first). The guard has no port
//!    counterpart; the engine's own check is the one that fires.
//! 4. **`_wrap_exception` becomes [`manager_error`].** Upstream re-raises a
//!    caught `BaseError` unchanged and otherwise builds one from the status
//!    code, the memory type and `str(e)` (`:75-82`). Rust's `?` already
//!    propagates the first case, and a foreign error (a `StoreError`, a
//!    `serde_json` failure) is converted at the call site, so what remains is
//!    the error *builder* — the same split `memory/errors.rs` records for the
//!    KV store.
//! 5. **The two static crypto helpers are not mirrored.** Upstream's
//!    `encrypt_memory_if_needed` / `decrypt_memory_if_needed` (`:115-155`) are
//!    `AesStorageCodec.encode` / `decode` verbatim — same empty-key passthrough,
//!    same warn-and-passthrough on failure (`codec/aes_storage_codec.py:22-54`).
//!    The port keeps the one implementation
//!    ([`crate::memory::long_term::codec::aes_storage_codec::AesStorageCodec`]),
//!    which the managers that encrypt take as a field (`VariableManager` does
//!    upstream too, `variable_manager.py:27`). The upstream file's only callers
//!    are its own unit tests (`test_base_memory_manager_crypto.py`), whose
//!    cases are the codec's (Y05).
//! 6. **`info`/`debug` tracing is dropped.** Upstream's `memory_logger` calls
//!    here are all `warning` (the codec's own warnings move with the codec,
//!    divergence 5).
//! 7. **[`parse_timestamp`] is shared here.** Upstream declares the same
//!    helper twice — `summary_manager.py:27-39` and
//!    `fragment_memory_manager.py:60-74` — and the fragment copy additionally
//!    passes a `datetime` through unchanged. Both units carry their timestamp
//!    as a `String` in this port, so that branch is unreachable and the one
//!    helper takes both callers (§5.1's "one definition" rule).

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::long_term::manage::mem_model::memory_unit::BaseMemoryUnit;
use crate::models::model::Model;

// ---- the trait (base_memory_manager.py:16) ----

/// Python `BaseMemoryManager` (`base_memory_manager.py:16`).
///
/// One implementation per memory type. The engine registers them by type
/// (`long_term_memory.py:332-338`): the fragment manager under three types, the
/// variable and summary managers under one each.
#[async_trait]
pub trait MemoryManager: Send + Sync {
    /// The `mem_type` attribute each constructor sets (`:62`, `:23`, `:32`) —
    /// the key the dispatchers log with, not necessarily one of the keys the
    /// manager answers to (the fragment manager's is the literal `"fragment"`).
    fn mem_type(&self) -> &str;

    /// Python `add_memories` (`:84`, `:125`, `:34`) — the units that were
    /// written, in the manager's own view.
    async fn add_memories(
        &self,
        request: AddMemoriesRequest<'_>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError>;

    /// Python `update` (`:90`, `:71`) — `None` where upstream's override is a
    /// `pass`.
    async fn update(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        new_memory: &str,
    ) -> Result<Option<bool>, BaseError>;

    /// Python `delete` (`:95`, `:99`) — `None` where upstream's override is a
    /// `pass`.
    async fn delete(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<bool>, BaseError>;

    /// Python `delete_by_user_id` (`:100`, `:110`) — `None` where upstream's
    /// override is a `pass`.
    async fn delete_by_user_id(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<Option<bool>, BaseError>;

    /// Python `get` (`:105`, `:138`) — the manager's own result object, or
    /// `None`.
    async fn get(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<Value>, BaseError>;

    /// Python `search` (`:110`, `:149`) — the hit objects, or `None` where
    /// upstream's override is a `pass`.
    async fn search(
        &self,
        request: ManagerSearchRequest<'_>,
    ) -> Result<Option<Vec<Value>>, BaseError>;
}

// ---- the two request structs ----

/// The `add_memories` call (`:85`) — four arguments, one of them the batch.
pub struct AddMemoriesRequest<'a> {
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `memories` — the batch, keyed by the memory type it was extracted as.
    pub memories: &'a BTreeMap<String, Vec<BaseMemoryUnit>>,
    /// `llm` — the model the fragment manager's conflict check runs against
    /// (the other managers ignore it, as upstream).
    pub llm: Option<&'a Model>,
}

/// The `search` call (`:111`) — upstream's positional arguments plus the
/// `mem_types` kwarg the managers read (`:228`, `:175`).
pub struct ManagerSearchRequest<'a> {
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `query`.
    pub query: &'a str,
    /// `top_k`.
    pub top_k: i64,
    /// `mem_types` — `None` (or an empty slice) means "every type this manager
    /// owns", the rule the index applies (`simple_memory_index.py:434`).
    pub mem_types: Option<&'a [String]>,
}

// ---- the shared helpers ----

/// `_validate_required_params` (`:22-58`) — the two empty-id guards, in
/// upstream's order (divergence 3).
pub fn validate_required_params(
    user_id: &str,
    scope_id: &str,
    status_code: StatusCode,
    memory_type: &str,
) -> Result<(), BaseError> {
    if user_id.is_empty() {
        return Err(manager_error(
            status_code,
            memory_type,
            "user_id is required",
        ));
    }
    if scope_id.is_empty() {
        return Err(manager_error(
            status_code,
            memory_type,
            "scope_id is required",
        ));
    }
    Ok(())
}

/// `_parse_timestamp` (`summary_manager.py:27-39`, `fragment_memory_manager.py:60-74`)
/// — the unit's timestamp, or "now" for an empty or unrecognised one.
///
/// Upstream tries two `strptime` layouts, then `datetime.fromisoformat`;
/// chrono has no `fromisoformat`, so the port answers RFC 3339 (an offset) and
/// the offset-less `Y-m-dTH:M:S` form (divergence 7).
pub fn parse_timestamp(ts: &str) -> DateTime<Utc> {
    if ts.is_empty() {
        return Utc::now();
    }

    for format in ["%Y-%m-%d %H-%M-%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(ts, format) {
            return naive.and_utc();
        }
    }
    if let Ok(datetime) = DateTime::parse_from_rfc3339(ts) {
        return datetime.with_timezone(&Utc);
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M:%S") {
        return naive.and_utc();
    }

    Utc::now()
}

/// One manager failure (`build_error(status_code, memory_type=…, error_msg=…)`,
/// `raise_error(status_code, memory_type=…, error_msg=…, cause=e)`) — the
/// `(memory_type, error_msg)` pair every code in the memory band renders
/// (divergence 4).
///
/// Built the way `memory/errors.rs` builds the KV-store bridge: the structured
/// params plus a read-through message, because the crate's
/// [`StatusCodeTemplate`] takes a literal message that overrides the template.
pub fn manager_error(
    status_code: StatusCode,
    memory_type: &str,
    error_msg: impl Into<String>,
) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(status_code)
        .with("memory_type", Value::from(memory_type))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(format!("memory manager operation failed: {error_msg}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::memory_unit::{
        FragmentMemoryUnit, MemoryType,
    };

    /// A manager whose every method answers the trait's simplest case — enough
    /// to hold the trait object the two dispatchers keep.
    struct StubManager;

    #[async_trait]
    impl MemoryManager for StubManager {
        fn mem_type(&self) -> &str {
            "stub"
        }

        async fn add_memories(
            &self,
            _request: AddMemoriesRequest<'_>,
        ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
            Ok(Vec::new())
        }

        async fn update(
            &self,
            _user_id: &str,
            _scope_id: &str,
            _mem_id: &str,
            _new_memory: &str,
        ) -> Result<Option<bool>, BaseError> {
            Ok(None)
        }

        async fn delete(
            &self,
            _user_id: &str,
            _scope_id: &str,
            _mem_id: &str,
        ) -> Result<Option<bool>, BaseError> {
            Ok(None)
        }

        async fn delete_by_user_id(
            &self,
            _user_id: &str,
            _scope_id: &str,
        ) -> Result<Option<bool>, BaseError> {
            Ok(None)
        }

        async fn get(
            &self,
            _user_id: &str,
            _scope_id: &str,
            _mem_id: &str,
        ) -> Result<Option<Value>, BaseError> {
            Ok(None)
        }

        async fn search(
            &self,
            _request: ManagerSearchRequest<'_>,
        ) -> Result<Option<Vec<Value>>, BaseError> {
            Ok(None)
        }
    }

    #[test]
    fn an_empty_user_id_is_the_operations_error() {
        // `:41-46` — reported under the caller's status code.
        let err = validate_required_params(
            "",
            "scope",
            StatusCode::MemoryAddMemoryExecutionError,
            "summary",
        )
        .expect_err("no user_id");
        assert_eq!(err.code(), 158002);

        // ... and the same guard under a different code.
        let err = validate_required_params(
            "",
            "scope",
            StatusCode::MemoryGetMemoryExecutionError,
            "summary",
        )
        .expect_err("no user_id");
        assert_eq!(err.code(), 158005);
    }

    #[test]
    fn an_empty_scope_id_is_the_operations_error() {
        // `:47-52` — checked after the user id.
        let err = validate_required_params(
            "user",
            "",
            StatusCode::MemoryDeleteMemoryExecutionError,
            "fragment",
        )
        .expect_err("no scope_id");
        assert_eq!(err.code(), 158003);
    }

    #[test]
    fn both_ids_present_pass_the_guard() {
        // `:53-58` — the index check has no port counterpart (divergence 3).
        assert!(validate_required_params(
            "user",
            "scope",
            StatusCode::MemoryAddMemoryExecutionError,
            "summary",
        )
        .is_ok());
    }

    #[test]
    fn a_manager_error_carries_the_type_and_the_reason() {
        // `:42-46` — `memory_type` and `error_msg` are the two params every
        // template in the memory band renders.
        let err = manager_error(StatusCode::MemoryGetMemoryExecutionError, "summary", "boom");
        assert_eq!(err.code(), 158005);
        assert!(err.to_string().contains("boom"));
        assert_eq!(
            err.params().get("memory_type"),
            Some(&Value::from("summary"))
        );
        assert_eq!(err.params().get("error_msg"), Some(&Value::from("boom")));
    }

    #[test]
    fn parse_timestamp_reads_upstreams_two_strptime_layouts() {
        // `summary_manager.py:33` — `"%Y-%m-%d %H-%M-%S"` and
        // `"%Y-%m-%d %H:%M:%S"`, both taken as UTC.
        let dashed = parse_timestamp("2026-01-02 03-04-05");
        let spaced = parse_timestamp("2026-01-02 03:04:05");
        assert_eq!(dashed, spaced);
        assert_eq!(dashed.to_rfc3339(), "2026-01-02T03:04:05+00:00");
    }

    #[test]
    fn parse_timestamp_reads_an_iso_answer() {
        // `datetime.fromisoformat` (`:35`) — the port's two forms
        // (divergence 7).
        assert_eq!(
            parse_timestamp("2026-01-02T03:04:05Z").to_rfc3339(),
            "2026-01-02T03:04:05+00:00"
        );
        assert_eq!(
            parse_timestamp("2026-01-02T03:04:05").to_rfc3339(),
            "2026-01-02T03:04:05+00:00"
        );
    }

    #[test]
    fn parse_timestamp_falls_back_to_now() {
        // `:37-39` — an empty or unparsable value is "now".
        let before = Utc::now();
        assert!((parse_timestamp("") - before).num_seconds().abs() < 2);
        assert!(
            (parse_timestamp("not a timestamp") - before)
                .num_seconds()
                .abs()
                < 2
        );
    }

    #[tokio::test]
    async fn the_trait_object_answers_through_the_trait_method() {
        // What the two dispatchers do: hold `Arc<dyn MemoryManager>` and read
        // `mem_type` off it (`write_manager.py:32`).
        let manager: std::sync::Arc<dyn MemoryManager> = std::sync::Arc::new(StubManager);
        assert_eq!(manager.mem_type(), "stub");

        let memories = BTreeMap::from([(
            "user_profile".to_string(),
            vec![BaseMemoryUnit::Fragment(FragmentMemoryUnit {
                mem_type: MemoryType::UserProfile,
                mem_id: "f1".to_string(),
                content: "likes tea".to_string(),
                message_mem_id: None,
                timestamp: String::new(),
                operation_type: None,
            })],
        )]);
        let units = manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &memories,
                llm: None,
            })
            .await
            .expect("add");
        assert!(units.is_empty());
    }
}
