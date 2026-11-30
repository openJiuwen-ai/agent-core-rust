//! Pregel configuration.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.config` (v0.1.19).
//!
//! ## Python → Rust mapping
//!
//! Python defines two `TypedDict`s — `PregelConfig` (external) and
//! `InnerPregelConfig` (adds `parent_ns`, internal). Both are `total=False`, so
//! every key is optional at runtime. Rust merges them into a single struct with
//! `Option` fields; the "internal-only" distinction is a doc note, not a type
//! boundary (`parent_ns` is set by [`PregelConfig::create_inner`] and by the
//! engine as it descends into subgraphs).
//!
//! Python also exports a mutable module-level `DEFAULT_PREGEL_CONFIG` singleton.
//! Rust deliberately does **not** mirror that: `Default` gives a fresh value per
//! call, avoiding shared mutable global state.

use serde::{Deserialize, Serialize};

use super::constants::{MAX_RECURSIVE_LIMIT, RECURSION_LIMIT};

/// Pregel execution config (Python `PregelConfig` + `InnerPregelConfig`).
///
/// Field names mirror Python's dict keys (`session_id` / `ns` /
/// `recursion_limit` / `parent_ns`) so the wire shape matches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PregelConfig {
    /// Session id (Python `session_id`). `None` disables checkpoint persistence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Namespace (Python `ns`) — the workflow id at top level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ns: Option<String>,
    /// Recursion limit (Python `recursion_limit`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recursion_limit: Option<usize>,
    /// Parent namespace (Python `InnerPregelConfig.parent_ns`, internal).
    /// `Some` marks a subgraph run; set by `create_inner` / by the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_ns: Option<String>,
}

impl Default for PregelConfig {
    fn default() -> Self {
        Self {
            session_id: None,
            ns: None,
            recursion_limit: Some(MAX_RECURSIVE_LIMIT),
            parent_ns: None,
        }
    }
}

impl PregelConfig {
    /// Build the internal config (Python `create_inner_config`).
    ///
    /// Copies `self` and fills `recursion_limit` with [`MAX_RECURSIVE_LIMIT`]
    /// when it is falsy. **Falsy in Python means `None` *or* `0`** — the check
    /// is `if not inner_config.get(RECURSION_LIMIT)`, so an explicit `0` is
    /// replaced too, not just a missing key. Preserved here deliberately.
    pub fn create_inner(&self) -> Self {
        let mut inner = self.clone();
        if inner.recursion_limit.unwrap_or(0) == 0 {
            inner.recursion_limit = Some(MAX_RECURSIVE_LIMIT);
        }
        inner
    }

    /// The effective recursion limit (falls back to the constant).
    pub fn limit(&self) -> usize {
        self.recursion_limit.unwrap_or(MAX_RECURSIVE_LIMIT)
    }
}

/// Python's `RECURSION_LIMIT` key spelling, exposed for JSON round-trips that
/// must speak the upstream wire format.
pub const RECURSION_LIMIT_KEY: &str = RECURSION_LIMIT;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_full_limit_and_no_ns() {
        let cfg = PregelConfig::default();
        assert_eq!(cfg.session_id, None);
        assert_eq!(cfg.ns, None);
        assert_eq!(cfg.parent_ns, None);
        assert_eq!(cfg.recursion_limit, Some(MAX_RECURSIVE_LIMIT));
        assert_eq!(cfg.limit(), MAX_RECURSIVE_LIMIT);
    }

    #[test]
    fn create_inner_fills_missing_limit() {
        let cfg = PregelConfig {
            session_id: Some("s".into()),
            ns: Some("wf".into()),
            recursion_limit: None,
            parent_ns: None,
        };
        let inner = cfg.create_inner();
        assert_eq!(inner.recursion_limit, Some(MAX_RECURSIVE_LIMIT));
        // copies the rest unchanged
        assert_eq!(inner.session_id.as_deref(), Some("s"));
        assert_eq!(inner.ns.as_deref(), Some("wf"));
    }

    #[test]
    fn create_inner_treats_zero_as_falsy() {
        // Python `if not config.get(RECURSION_LIMIT)` — 0 is falsy, so it is
        // replaced by the constant rather than honoured as a zero budget.
        let cfg = PregelConfig {
            recursion_limit: Some(0),
            ..Default::default()
        };
        assert_eq!(cfg.create_inner().recursion_limit, Some(MAX_RECURSIVE_LIMIT));
    }

    #[test]
    fn create_inner_keeps_explicit_limit() {
        let cfg = PregelConfig {
            recursion_limit: Some(7),
            ..Default::default()
        };
        assert_eq!(cfg.create_inner().recursion_limit, Some(7));
        assert_eq!(cfg.limit(), 7);
    }

    #[test]
    fn serde_omits_none_fields() {
        let cfg = PregelConfig::default();
        let v = serde_json::to_value(&cfg).expect("serialize");
        assert_eq!(v["recursion_limit"], serde_json::json!(MAX_RECURSIVE_LIMIT));
        assert!(v.get("session_id").is_none(), "None must be skipped: {v}");
        assert!(v.get("ns").is_none(), "None must be skipped: {v}");
        assert!(v.get("parent_ns").is_none(), "None must be skipped: {v}");
    }
}
