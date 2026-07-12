//! Runner base types - the `Result`/`TagMatchStrategy` shared by the
//! resource-manager and remote-client subsystems.
//!
//! Mirrors Java `com.openjiuwen.core.runner.base.{Result, TagMatchStrategy}`.

use crate::common::exception::BaseError;

/// Type-safe result for runner operations (Ok | Error).
///
/// Mirrors Java `base.Result<T>` (sealed interface `permits Ok, Error`).
/// Named `RunnerResult` here to avoid shadowing `std::result::Result` in
/// call sites that `use` this module - the module path `base::Result` still
/// reads naturally.
#[derive(Debug)]
pub enum RunnerResult<T> {
    Ok(T),
    Error(BaseError),
}

impl<T> RunnerResult<T> {
    pub fn is_ok(&self) -> bool {
        matches!(self, RunnerResult::Ok(_))
    }

    pub fn is_error(&self) -> bool {
        matches!(self, RunnerResult::Error(_))
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            RunnerResult::Ok(v) => Some(v),
            RunnerResult::Error(_) => None,
        }
    }

    pub fn error(&self) -> Option<&BaseError> {
        match self {
            RunnerResult::Ok(_) => None,
            RunnerResult::Error(e) => Some(e),
        }
    }

    /// Convert to `Result<T, BaseError>` for ergonomics.
    pub fn into_result(self) -> Result<T, BaseError> {
        match self {
            RunnerResult::Ok(v) => Ok(v),
            RunnerResult::Error(e) => Err(e),
        }
    }
}

/// Strategy for matching multiple tags when querying/filtering resources.
///
/// Mirrors Java `base.TagMatchStrategy`. Java also carries a lowercase string
/// `value` ("all"/"any"); Rust exposes it via `as_str()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TagMatchStrategy {
    /// Resource must contain ALL specified tags.
    All,
    /// Resource must contain ANY of the specified tags.
    Any,
}

impl TagMatchStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            TagMatchStrategy::All => "all",
            TagMatchStrategy::Any => "any",
        }
    }

    /// Parse from the lowercase string value (mirrors Java's value-based lookup).
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "all" => Some(TagMatchStrategy::All),
            "any" => Some(TagMatchStrategy::Any),
            _ => None,
        }
    }
}

impl Default for TagMatchStrategy {
    fn default() -> Self {
        TagMatchStrategy::All
    }
}

/// Decide whether a resource tagged with `resource_tags` matches a query for
/// `query_tags` under `strategy`. This is the single place the tag-matching
/// rule lives; the resource-manager and remote-client both route through it.
///
/// Semantics mirror Java `TagMgr`:
/// - `query_tags` empty -> matches any resource (no constraint).
/// - `All`: every query tag must be present in the resource's tags.
/// - `Any`: at least one query tag must be present.
pub fn tags_match(
    resource_tags: &[String],
    query_tags: &[String],
    strategy: TagMatchStrategy,
) -> bool {
    if query_tags.is_empty() {
        return true;
    }
    match strategy {
        TagMatchStrategy::All => query_tags
            .iter()
            .all(|q| resource_tags.iter().any(|r| r == q)),
        TagMatchStrategy::Any => query_tags
            .iter()
            .any(|q| resource_tags.iter().any(|r| r == q)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{StatusCode, build_error};

    #[test]
    fn result_ok_accessors() {
        let r: RunnerResult<i32> = RunnerResult::Ok(42);
        assert!(r.is_ok());
        assert!(!r.is_error());
        assert_eq!(r.value(), Some(&42));
        assert!(r.error().is_none());
        assert_eq!(r.into_result().unwrap(), 42);
    }

    #[test]
    fn result_error_accessors() {
        let r: RunnerResult<i32> = RunnerResult::Error(build_error(StatusCode::RunnerError, "boom"));
        assert!(r.is_error());
        assert_eq!(r.error().unwrap().status(), StatusCode::RunnerError);
        assert!(r.into_result().is_err());
    }

    #[test]
    fn tag_match_strategy_roundtrip() {
        assert_eq!(TagMatchStrategy::All.as_str(), "all");
        assert_eq!(TagMatchStrategy::Any.as_str(), "any");
        assert_eq!(TagMatchStrategy::from_str("ALL"), Some(TagMatchStrategy::All));
        assert_eq!(TagMatchStrategy::from_str("any"), Some(TagMatchStrategy::Any));
        assert_eq!(TagMatchStrategy::from_str("nope"), None);
        assert_eq!(TagMatchStrategy::default(), TagMatchStrategy::All);
    }

    #[test]
    fn tags_match_empty_query_matches_all() {
        assert!(tags_match(&["a".to_string()], &[], TagMatchStrategy::All));
        assert!(tags_match(&[], &[], TagMatchStrategy::Any));
    }

    #[test]
    fn tags_match_all_requires_every_query_tag() {
        let res = vec!["a".to_string(), "b".to_string()];
        assert!(tags_match(&res, &["a".to_string()], TagMatchStrategy::All));
        assert!(tags_match(&res, &["a".to_string(), "b".to_string()], TagMatchStrategy::All));
        assert!(!tags_match(&res, &["a".to_string(), "c".to_string()], TagMatchStrategy::All));
    }

    #[test]
    fn tags_match_any_requires_one() {
        let res = vec!["a".to_string(), "b".to_string()];
        assert!(tags_match(&res, &["a".to_string(), "c".to_string()], TagMatchStrategy::Any));
        assert!(!tags_match(&res, &["c".to_string(), "d".to_string()], TagMatchStrategy::Any));
    }
}
