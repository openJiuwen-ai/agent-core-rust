//! `Tag` constants + `TagMatchStrategy` / `TagUpdateStrategy` enums.
//!
//! Ported from `com.openjiuwen.core.runner.base.{Tag, TagMatchStrategy,
//! TagUpdateStrategy}`. `TagMatchStrategy` + `tags_match` move here from the
//! former `base.rs` (consumers reach them via `crate::common::...` —
//! the `common/mod.rs` re-exports keep those paths working).

/// Tag type constants for categorizing and filtering resources (java `Tag`
/// final class of static constants).
pub mod tag {
    /// Special tag matching all resources (java `Tag.ALL = "*"`).
    pub const ALL: &str = "*";
    /// Default tag for untagged resources (java `Tag.GLOBAL = "__global__"`).
    pub const GLOBAL: &str = "__global__";
    /// Active state tag (java `Tag.ACTIVE = "__active__"`).
    pub const ACTIVE: &str = "__active__";
    /// Inactive state tag (java `Tag.INACTIVE = "__inactive__"`).
    pub const INACTIVE: &str = "__inactive__";
}

/// Strategy for matching multiple tags when querying/filtering resources
/// (java `TagMatchStrategy`).
///
/// Java also carries a lowercase string `value` ("all"/"any"); Rust exposes it
/// via [`as_str`](Self::as_str).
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

    /// Parse from the lowercase string value (mirrors java's value-based lookup).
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

/// Strategy for updating resource tags (java `TagUpdateStrategy`).
///
/// Note: java's `REPLACE` carries the lowercase value `"isReplace"` (not
/// `"replace"`); `as_str` mirrors that exactly for config-file parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TagUpdateStrategy {
    /// Merge new tags with existing tags (java `MERGE = "merge"`).
    Merge,
    /// Replace all existing tags with new tags (java `REPLACE = "isReplace"`).
    Replace,
}

impl TagUpdateStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            TagUpdateStrategy::Merge => "merge",
            TagUpdateStrategy::Replace => "isReplace",
        }
    }

    /// Parse from the lowercase string value (mirrors java's value-based lookup;
    /// accepts both `"isReplace"` and the friendlier `"replace"`).
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "merge" => Some(TagUpdateStrategy::Merge),
            "isreplace" | "replace" => Some(TagUpdateStrategy::Replace),
            _ => None,
        }
    }
}

impl Default for TagUpdateStrategy {
    fn default() -> Self {
        TagUpdateStrategy::Merge
    }
}

/// Decide whether a resource tagged with `resource_tags` matches a query for
/// `query_tags` under `strategy`. The single place the tag-matching rule
/// lives; the resource-manager and remote-client both route through it.
///
/// Semantics mirror java `TagMgr`:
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

    #[test]
    fn tag_constants() {
        assert_eq!(tag::ALL, "*");
        assert_eq!(tag::GLOBAL, "__global__");
        assert_eq!(tag::ACTIVE, "__active__");
        assert_eq!(tag::INACTIVE, "__inactive__");
    }

    #[test]
    fn tag_match_strategy_roundtrip() {
        assert_eq!(TagMatchStrategy::All.as_str(), "all");
        assert_eq!(TagMatchStrategy::Any.as_str(), "any");
        assert_eq!(
            TagMatchStrategy::from_str("ALL"),
            Some(TagMatchStrategy::All)
        );
        assert_eq!(
            TagMatchStrategy::from_str("any"),
            Some(TagMatchStrategy::Any)
        );
        assert_eq!(TagMatchStrategy::from_str("nope"), None);
        assert_eq!(TagMatchStrategy::default(), TagMatchStrategy::All);
    }

    #[test]
    fn tag_update_strategy_roundtrip() {
        assert_eq!(TagUpdateStrategy::Merge.as_str(), "merge");
        // java parity: the REPLACE value is literally "isReplace".
        assert_eq!(TagUpdateStrategy::Replace.as_str(), "isReplace");
        assert_eq!(
            TagUpdateStrategy::from_str("merge"),
            Some(TagUpdateStrategy::Merge)
        );
        assert_eq!(
            TagUpdateStrategy::from_str("isReplace"),
            Some(TagUpdateStrategy::Replace)
        );
        assert_eq!(
            TagUpdateStrategy::from_str("replace"),
            Some(TagUpdateStrategy::Replace)
        );
        assert_eq!(TagUpdateStrategy::default(), TagUpdateStrategy::Merge);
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
        assert!(tags_match(
            &res,
            &["a".to_string(), "b".to_string()],
            TagMatchStrategy::All
        ));
        assert!(!tags_match(
            &res,
            &["a".to_string(), "c".to_string()],
            TagMatchStrategy::All
        ));
    }

    #[test]
    fn tags_match_any_requires_one() {
        let res = vec!["a".to_string(), "b".to_string()];
        assert!(tags_match(
            &res,
            &["a".to_string(), "c".to_string()],
            TagMatchStrategy::Any
        ));
        assert!(!tags_match(
            &res,
            &["c".to_string(), "d".to_string()],
            TagMatchStrategy::Any
        ));
    }
}
