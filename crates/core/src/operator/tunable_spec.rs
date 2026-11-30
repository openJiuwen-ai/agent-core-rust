//! Describes a single tunable parameter of an operator.
//!
//! Ported from `com.openjiuwen.core.operator.TunableSpec` (Java record). The
//! constraint is carried as an opaque `serde_json::Value` (Java `Object`) since
//! it is free-form metadata (e.g. `{"type":"bool"}`, `{"type":"int","min":0,"max":5}`).

use serde_json::Value;

/// Describes a single tunable parameter of an operator (Java `TunableSpec` record).
///
/// - `name` — parameter name
/// - `kind` — tunable kind, for example `"prompt"` or `"discrete"` or `"text"`
/// - `path` — path of the parameter inside the operator
/// - `constraint` — optional constraint metadata (free-form `Value`)
#[derive(Debug, Clone)]
pub struct TunableSpec {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub constraint: Value,
}

impl TunableSpec {
    /// Full constructor (mirrors the 4-field record canonical ctor).
    pub fn new(name: impl Into<String>, kind: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            path: path.into(),
            constraint: Value::Null,
        }
    }

    /// 4-field constructor with an explicit constraint (mirrors the record
    /// canonical `(name, kind, path, constraint)`).
    pub fn with_constraint(
        name: impl Into<String>,
        kind: impl Into<String>,
        path: impl Into<String>,
        constraint: Value,
    ) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            path: path.into(),
            constraint,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn new_defaults_constraint_to_null() {
        // Mirrors the 3-arg record overload `TunableSpec(name, kind, path)` which
        // delegates to `this(name, kind, path, null)`.
        let s = TunableSpec::new("system_prompt", "prompt", "system_prompt");
        assert_eq!(s.name, "system_prompt");
        assert_eq!(s.kind, "prompt");
        assert_eq!(s.path, "system_prompt");
        assert_eq!(s.constraint, Value::Null);
    }

    #[test]
    fn with_constraint_carries_metadata() {
        let s = TunableSpec::with_constraint(
            "max_retries",
            "discrete",
            "max_retries",
            json!({"type": "int", "min": 0, "max": 5}),
        );
        assert_eq!(s.constraint, json!({"type": "int", "min": 0, "max": 5}));
    }
}
