//! Input validation for the graph engine's add and search — the port of
//! `openjiuwen/core/memory/graph/graph_memory/validate_input.py` (82 lines).
//!
//! Two guards, both raising `MEMORY_STORE_VALIDATION_INVALID` (158008) with
//! `store_type = "graph mem store"` — note the *other* store label; `utils.rs`
//! uses `"graph memory"`, and both are upstream's (`:17`, `utils.py:30`).
//!
//! # Divergences (documented)
//!
//! 1. **The `isinstance` guards are the parameter types.** Upstream tests
//!    `isinstance(src_type, EpisodeType)` (`:46`), `isinstance(user_id, str)`
//!    (`:52`, `:71`) and `isinstance(s, bool)` (`:75`) before checking a
//!    value; the port's [`EpisodeType`], `&str` and (for `content_fmt_kwargs`)
//!    `BTreeMap<String, String>` make every one of them unrepresentable, so
//!    only the value tests remain. Each keeps upstream's `error_msg`.
//! 2. **`validate_search_input` drops `settings`.** Its only use upstream is
//!    the bool test of divergence 1 (`:75-81`); Y20's `search` still takes the
//!    three flags, it just cannot pass one that is not a bool.
//! 3. **`user_id: str | list[str]` is the caller's `Vec<String>`.**
//!    Upstream normalizes a single id to a one-element list and answers the
//!    list (`:67-69`, `:81`); the port's caller holds the list already.
//! 4. **A non-empty `content_fmt_kwargs` is required when supplied.** That is
//!    upstream's own rule — `if not (content_fmt_kwargs and
//!    isinstance(…, dict))` (`:28`) rejects an *empty* dict — kept as it
//!    stands.

use std::collections::BTreeMap;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::graph::config::EpisodeType;
use serde_json::Value;

/// `_STORE_TYPE` (`:17`) — the add/search band's store label.
const STORE_TYPE: &str = "graph mem store";

/// `build_error(MEMORY_STORE_VALIDATION_INVALID, store_type=_STORE_TYPE,
/// error_msg=…)` (`:24-28`).
fn validation_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryStoreValidationInvalid)
        .with("store_type", Value::from(STORE_TYPE))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// `validate_add_memory_input` (`:20-56`) — check one `add_memory` call
/// (divergences 1, 4).
///
/// `user_id_max_length` is `db_storage_config.user_id` (32 by default), the
/// bound the `user_id` argument is held to.
pub fn validate_add_memory_input(
    user_id_max_length: usize,
    src_type: EpisodeType,
    user_id: &str,
    content_fmt_kwargs: Option<&BTreeMap<String, String>>,
) -> Result<(), BaseError> {
    // `:25-33` — supplied at all, then every entry a non-empty string pair.
    if let Some(kwargs) = content_fmt_kwargs {
        if kwargs.is_empty() {
            return Err(validation_error(
                "When supplied, content_fmt_kwargs must be of type dict[str, str] and not empty",
            ));
        }
        if kwargs
            .iter()
            .any(|(key, value)| key.is_empty() || value.is_empty())
        {
            return Err(validation_error(
                "content_fmt_kwargs must have non-empty keys and values of string type",
            ));
        }
    }

    // `:47-51` — `isinstance(src_type, EpisodeType)` is the parameter's type.
    let _ = src_type;

    // `:52-56` — `1 <= len(user_id.strip()) <= user_id_max_length`.
    let stripped = user_id.trim();
    if stripped.is_empty() || stripped.chars().count() > user_id_max_length {
        return Err(validation_error(format!(
            "user_id must be a string of length <= {user_id_max_length} (preferably UUID4)"
        )));
    }
    Ok(())
}

/// `validate_search_input` (`:59-82`) — check one `search` call and answer the
/// ids it validated (divergences 1-3).
pub fn validate_search_input(query: &str, user_id: &[String]) -> Result<(), BaseError> {
    // `:61-66`.
    if query.trim().is_empty() {
        return Err(validation_error("query must be a non-empty string value"));
    }
    // `:70-74` — `uid.strip() and len(uid) <= 32` for every id.
    if user_id
        .iter()
        .any(|uid| uid.trim().is_empty() || uid.chars().count() > 32)
    {
        return Err(validation_error(
            "user_id must be a non-empty string of length <= 32 or a list of such strings",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kwargs(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn a_well_formed_add_input_passes() {
        // :20-56.
        assert!(validate_add_memory_input(32, EpisodeType::Conversation, "u1", None).is_ok());
        assert!(validate_add_memory_input(
            32,
            EpisodeType::Document,
            "u1",
            Some(&kwargs(&[("user", "张三")]))
        )
        .is_ok());
    }

    #[test]
    fn an_empty_content_fmt_kwargs_is_rejected() {
        // :27-32 — `content_fmt_kwargs and …` rejects the empty dict.
        let error =
            validate_add_memory_input(32, EpisodeType::Conversation, "u1", Some(&BTreeMap::new()))
                .expect_err("rejects");
        assert_eq!(error.code(), 158008);
        assert!(error.to_string().contains("not empty"));
    }

    #[test]
    fn a_blank_key_or_value_is_rejected() {
        // :33-38.
        for pairs in [&[("", "v")][..], &[("k", "")][..]] {
            let error =
                validate_add_memory_input(32, EpisodeType::Json, "u1", Some(&kwargs(pairs)))
                    .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("non-empty keys and values"));
        }
    }

    #[test]
    fn the_user_id_length_bound_is_upstreams() {
        // :52-56 — 1 to `user_id_max_length` after stripping.
        assert!(validate_add_memory_input(3, EpisodeType::Json, "abc", None).is_ok());
        assert!(validate_add_memory_input(3, EpisodeType::Json, "  abc  ", None).is_ok());

        for user_id in ["", "   ", "abcd"] {
            let error = validate_add_memory_input(3, EpisodeType::Json, user_id, None)
                .expect_err("rejects");
            assert_eq!(error.code(), 158008, "{user_id}");
            assert!(error.to_string().contains("user_id must be a string"));
        }
    }

    #[test]
    fn a_well_formed_search_input_passes() {
        // :59-82.
        assert!(validate_search_input("alice", &["u1".to_string()]).is_ok());
        assert!(validate_search_input("alice", &[]).is_ok());
        assert!(validate_search_input("alice", &[format!("u{}", "x".repeat(31))]).is_ok());
    }

    #[test]
    fn a_blank_query_is_rejected() {
        // :61-66.
        for query in ["", "   "] {
            let error = validate_search_input(query, &["u1".to_string()]).expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error
                .to_string()
                .contains("query must be a non-empty string"));
        }
    }

    #[test]
    fn a_blank_or_overlong_search_user_id_is_rejected() {
        // :70-74 — `uid.strip() and len(uid) <= 32`.
        for user_id in ["", "  ", &"y".repeat(33)] {
            let error =
                validate_search_input("alice", &[user_id.to_string()]).expect_err("rejects");
            assert_eq!(error.code(), 158008, "{user_id:?}");
            assert!(error.to_string().contains("length <= 32"));
        }
    }
}
