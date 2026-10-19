//! The graph search filter language — the port of
//! `openjiuwen/core/foundation/store/query/{base.py,__init__.py}` (plan §7.2).
//!
//! `SearchConfig.filter_expr` carries one of these, and `GraphMemory` builds
//! them to scope a search to one user or one object type
//! (`graph_memory/base.py:654,783,1068`). The tree is plain data: the store
//! the caller injects is what turns it into a backend expression.
//!
//! # Divergences (documented)
//!
//! 1. **`to_expr` and the backend registry are not mirrored.** Upstream every
//!    node's `to_expr(database)` looks up a `QueryLanguageDefinition`
//!    registered per backend (`base.py:15-58,70-73`) — the milvus and chroma
//!    renderers live in `query/{milvus,chroma}_query_func.py`, outside the
//!    ported range (§1.4.1). The injected graph store does its own rendering,
//!    so [`QueryExpr`] here is the expression itself and nothing else.
//!    `sanitize_str` (`:61-68`), a helper for those renderers, goes with them.
//! 2. **The node classes are variants of one enum.** Upstream is a pydantic
//!    base class plus eight subclasses; the port keeps the same information as
//!    [`QueryExpr`] variants — the treatment `memory_unit.rs` gives
//!    `BaseMemoryUnit`.
//! 3. **`LogicalExpr.operator` is an enum.** Upstream types it `str` with four
//!    documented values; [`LogicalOperator`] makes the four the only ones.
//! 4. **`MatchExpr.match_mode` is an enum** for the same reason
//!    (`base.py:185`).
//! 5. **`in_list` takes a `Vec`.** Upstream accepts any `Sequence | set` and
//!    uses `next(iter(values))` for the one-element case (`:224-228`); a `Vec`
//!    is the port's sequence, and its first element is the same thing.
//! 6. **`chain_filters` takes the list by value.** Upstream pops the first
//!    element off the caller's list (`:263-269`); the port folds the owned
//!    vector, which is the same expression without the side effect.

use std::ops::{BitAnd, BitOr, BitXor, Not};

use serde_json::Value;

// ---- MatchExpr.match_mode (base.py:185) ----

/// Python `Literal["prefix", "suffix", "infix", "exact"]` (`base.py:185`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MatchMode {
    /// `"prefix"`.
    Prefix,
    /// `"suffix"`.
    Suffix,
    /// `"infix"`.
    Infix,
    /// `"exact"` — the default (`base.py:185`).
    #[default]
    Exact,
}

impl MatchMode {
    /// The upstream literal.
    pub fn as_str(self) -> &'static str {
        match self {
            MatchMode::Prefix => "prefix",
            MatchMode::Suffix => "suffix",
            MatchMode::Infix => "infix",
            MatchMode::Exact => "exact",
        }
    }
}

// ---- LogicalExpr.operator (base.py:45-59,167) ----

/// The logical operators `QueryExpr`'s `&` / `|` / `^` / `~` build
/// (`base.py:45-59`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogicalOperator {
    /// `&` (`base.py:47`).
    And,
    /// `|` (`base.py:51`).
    Or,
    /// `^` (`base.py:55`).
    Xor,
    /// `~` (`base.py:59`).
    Not,
}

impl LogicalOperator {
    /// The operator string upstream stores.
    pub fn as_str(self) -> &'static str {
        match self {
            LogicalOperator::And => "and",
            LogicalOperator::Or => "or",
            LogicalOperator::Xor => "xor",
            LogicalOperator::Not => "not",
        }
    }
}

// ---- QueryExpr (base.py:42) ----

/// Python `QueryExpr` and its eight subclasses (`base.py:42-190`) as one enum
/// (divergence 2).
#[derive(Clone, Debug, PartialEq)]
pub enum QueryExpr {
    /// `CustomExpr` (`:76`) — an expression the caller already rendered.
    Custom {
        /// `expr` (`:79`).
        expr: Value,
    },
    /// `ComparisonExpr` (`:86`) — `field <operator> value`.
    Comparison {
        /// `field` (`:89`).
        field: String,
        /// `operator` (`:90`) — `==`, `!=`, `>`, `<`, `>=`, `<=`.
        operator: String,
        /// `value` (`:91`).
        value: Value,
    },
    /// `RangeExpr` (`:99`) — `field in (…)` / `field like …`.
    Range {
        /// `field` (`:102`).
        field: String,
        /// `operator` (`:103`) — `in` or `like`, or a backend wildcard.
        operator: String,
        /// `value` (`:104`).
        value: Value,
    },
    /// `ArithmeticExpr` (`:112`) — an arithmetic-then-compare predicate.
    Arithmetic {
        /// `field` (`:115`).
        field: String,
        /// `arithmetic_operator` (`:116`) — `+`, `-`, `*`, `/`, `%`, `**`.
        arithmetic_operator: String,
        /// `arithmetic_value` (`:117`).
        arithmetic_value: f64,
        /// `comparison_operator` (`:118`).
        comparison_operator: String,
        /// `comparison_value` (`:119`).
        comparison_value: f64,
    },
    /// `NullExpr` (`:127`).
    Null {
        /// `field` (`:130`).
        field: String,
        /// `is_null` (`:131`) — true for `IS NULL`, false for `IS NOT NULL`.
        is_null: bool,
    },
    /// `JSONExpr` (`:139`) — compare one key of a JSON field.
    Json {
        /// `field` (`:142`).
        field: String,
        /// `key` (`:143`).
        key: String,
        /// `operator` (`:144`).
        operator: String,
        /// `value` (`:145`).
        value: Value,
    },
    /// `ArrayExpr` (`:153`) — compare an array field, optionally at an index.
    Array {
        /// `field` (`:156`).
        field: String,
        /// `index` (`:157`), default `None`.
        index: Option<i64>,
        /// `operator` (`:158`).
        operator: String,
        /// `value` (`:159`).
        value: Value,
    },
    /// `LogicalExpr` (`:167`).
    Logical {
        /// `operator` (`:170`, divergence 3).
        operator: LogicalOperator,
        /// `left` (`:171`) — the operand; for `not` it is the negated side
        /// (`:59`).
        left: Box<QueryExpr>,
        /// `right` (`:172`), `None` for `not`.
        right: Option<Box<QueryExpr>>,
    },
    /// `MatchExpr` (`:180`).
    Match {
        /// `field` (`:183`).
        field: String,
        /// `value` (`:184`).
        value: String,
        /// `match_mode` (`:185`, divergence 4).
        match_mode: MatchMode,
    },
}

impl QueryExpr {
    /// `&` (`base.py:45-47`).
    pub fn and(self, other: QueryExpr) -> QueryExpr {
        QueryExpr::logical(LogicalOperator::And, self, Some(other))
    }

    /// `|` (`base.py:49-51`).
    pub fn or(self, other: QueryExpr) -> QueryExpr {
        QueryExpr::logical(LogicalOperator::Or, self, Some(other))
    }

    /// `^` (`base.py:53-55`).
    pub fn xor(self, other: QueryExpr) -> QueryExpr {
        QueryExpr::logical(LogicalOperator::Xor, self, Some(other))
    }

    /// `~` (`base.py:57-59`) — the operand lands in `left`, `right` is `None`.
    pub fn negate(self) -> QueryExpr {
        QueryExpr::logical(LogicalOperator::Not, self, None)
    }

    fn logical(operator: LogicalOperator, left: QueryExpr, right: Option<QueryExpr>) -> QueryExpr {
        QueryExpr::Logical {
            operator,
            left: Box::new(left),
            right: right.map(Box::new),
        }
    }
}

impl BitAnd for QueryExpr {
    type Output = QueryExpr;

    fn bitand(self, other: QueryExpr) -> QueryExpr {
        self.and(other)
    }
}

impl BitOr for QueryExpr {
    type Output = QueryExpr;

    fn bitor(self, other: QueryExpr) -> QueryExpr {
        self.or(other)
    }
}

impl BitXor for QueryExpr {
    type Output = QueryExpr;

    fn bitxor(self, other: QueryExpr) -> QueryExpr {
        self.xor(other)
    }
}

impl Not for QueryExpr {
    type Output = QueryExpr;

    fn not(self) -> QueryExpr {
        self.negate()
    }
}

// ---- the factory functions (base.py:194-269) ----

/// `eq` (`base.py:194`).
pub fn eq(field: &str, value: impl Into<Value>) -> QueryExpr {
    comparison(field, "==", value)
}

/// `ne` (`base.py:199`).
pub fn ne(field: &str, value: impl Into<Value>) -> QueryExpr {
    comparison(field, "!=", value)
}

/// `gt` (`base.py:204`).
pub fn gt(field: &str, value: impl Into<Value>) -> QueryExpr {
    comparison(field, ">", value)
}

/// `lt` (`base.py:209`).
pub fn lt(field: &str, value: impl Into<Value>) -> QueryExpr {
    comparison(field, "<", value)
}

/// `gte` (`base.py:214`).
pub fn gte(field: &str, value: impl Into<Value>) -> QueryExpr {
    comparison(field, ">=", value)
}

/// `lte` (`base.py:219`).
pub fn lte(field: &str, value: impl Into<Value>) -> QueryExpr {
    comparison(field, "<=", value)
}

/// `in_list` (`base.py:224`) — a one-element list is the equality comparison
/// (`:226-227`).
pub fn in_list<I, V>(field: &str, values: I) -> QueryExpr
where
    I: IntoIterator<Item = V>,
    V: Into<Value>,
{
    let values: Vec<Value> = values.into_iter().map(Into::into).collect();
    if values.len() == 1 {
        return comparison(field, "==", values.into_iter().next().expect("one value"));
    }
    QueryExpr::Range {
        field: field.to_string(),
        operator: "in".to_string(),
        value: Value::Array(values),
    }
}

/// `wildcard_match` (`base.py:231`).
pub fn wildcard_match(field: &str, pattern: &str, operator: &str) -> QueryExpr {
    QueryExpr::Range {
        field: field.to_string(),
        operator: operator.to_string(),
        value: Value::String(pattern.to_string()),
    }
}

/// `is_null` (`base.py:236`).
pub fn is_null(field: &str) -> QueryExpr {
    QueryExpr::Null {
        field: field.to_string(),
        is_null: true,
    }
}

/// `is_not_null` (`base.py:241`).
pub fn is_not_null(field: &str) -> QueryExpr {
    QueryExpr::Null {
        field: field.to_string(),
        is_null: false,
    }
}

/// `json_key` (`base.py:246`).
pub fn json_key(field: &str, key: &str, operator: &str, value: impl Into<Value>) -> QueryExpr {
    QueryExpr::Json {
        field: field.to_string(),
        key: key.to_string(),
        operator: operator.to_string(),
        value: value.into(),
    }
}

/// `array_index` (`base.py:251`).
pub fn array_index(field: &str, index: i64, operator: &str, value: impl Into<Value>) -> QueryExpr {
    QueryExpr::Array {
        field: field.to_string(),
        index: Some(index),
        operator: operator.to_string(),
        value: value.into(),
    }
}

/// `filter_user` (`base.py:256`) — one user id or several, over `user_id_field`
/// (upstream's default `"user_id"` is spelled at the call site).
pub fn filter_user<S: AsRef<str>>(
    users: impl IntoIterator<Item = S>,
    user_id_field: &str,
) -> QueryExpr {
    in_list(
        user_id_field,
        users.into_iter().map(|user| user.as_ref().to_string()),
    )
}

/// `chain_filters` (`base.py:263`) — AND the list together, `None` when empty.
pub fn chain_filters(filters: Vec<QueryExpr>) -> Option<QueryExpr> {
    filters.into_iter().reduce(QueryExpr::and)
}

fn comparison(field: &str, operator: &str, value: impl Into<Value>) -> QueryExpr {
    QueryExpr::Comparison {
        field: field.to_string(),
        operator: operator.to_string(),
        value: value.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_operators_build_and_or_xor_not_nodes() {
        // base.py:45-59 — `&`, `|`, `^`, `~`.
        let left = eq("user_id", "u1");
        let right = eq("obj_type", "Entity");

        let QueryExpr::Logical {
            operator,
            left: lhs,
            right: Some(rhs),
        } = left.clone() & right.clone()
        else {
            panic!("and");
        };
        assert_eq!(operator, LogicalOperator::And);
        assert_eq!(operator.as_str(), "and");
        assert_eq!(*lhs, left.clone());
        assert_eq!(*rhs, right.clone());

        assert_eq!(
            logical_operator(left.clone() | right.clone()),
            LogicalOperator::Or
        );
        assert_eq!(
            logical_operator(left.clone() ^ right.clone()),
            LogicalOperator::Xor
        );

        // `~` puts the operand in `left` and leaves `right` empty (base.py:59).
        let QueryExpr::Logical {
            operator,
            left: lhs,
            right,
        } = !left.clone()
        else {
            panic!("not");
        };
        assert_eq!(operator, LogicalOperator::Not);
        assert!(right.is_none());
        assert_eq!(*lhs, left);
    }

    fn logical_operator(expr: QueryExpr) -> LogicalOperator {
        match expr {
            QueryExpr::Logical { operator, .. } => operator,
            other => panic!("expected a logical node, got {other:?}"),
        }
    }

    #[test]
    fn every_comparison_builder_carries_its_operator() {
        // base.py:194-221.
        let cases = [
            (eq("f", 1), "=="),
            (ne("f", 1), "!="),
            (gt("f", 1), ">"),
            (lt("f", 1), "<"),
            (gte("f", 1), ">="),
            (lte("f", 1), "<="),
        ];
        for (expr, operator) in cases {
            assert_eq!(expr, comparison("f", operator, 1), "{operator}");
        }
    }

    #[test]
    fn in_list_collapses_to_equality_for_one_value() {
        // base.py:224-228 — `if len(values) == 1`.
        assert_eq!(in_list("f", ["x"]), eq("f", "x"));
        assert_eq!(
            in_list("f", ["x", "y"]),
            QueryExpr::Range {
                field: "f".to_string(),
                operator: "in".to_string(),
                value: json!(["x", "y"]),
            }
        );
    }

    #[test]
    fn filter_user_wraps_one_user_id_the_same_way() {
        // base.py:256-260 — a bare string becomes a one-element list.
        assert_eq!(filter_user(["u1"], "user_id"), eq("user_id", "u1"));
        assert_eq!(
            filter_user(["u1", "u2"], "user_id"),
            in_list("user_id", ["u1", "u2"])
        );
        // The field name is a parameter.
        assert_eq!(filter_user(["u1"], "owner"), eq("owner", "u1"));
    }

    #[test]
    fn chain_filters_folds_left_and_answers_none_when_empty() {
        // base.py:263-269.
        assert_eq!(chain_filters(vec![]), None);

        let a = eq("a", 1);
        let b = eq("b", 2);
        let c = eq("c", 3);
        assert_eq!(chain_filters(vec![a.clone()]), Some(a.clone()));

        let chained = chain_filters(vec![a.clone(), b.clone(), c.clone()]).expect("chain");
        // ((a & b) & c) — left-folded, as upstream's loop builds it.
        assert_eq!(chained, a.and(b).and(c));
    }

    #[test]
    fn the_null_and_array_and_json_builders_keep_their_fields() {
        // base.py:236-253.
        assert_eq!(
            is_null("f"),
            QueryExpr::Null {
                field: "f".to_string(),
                is_null: true
            }
        );
        assert_eq!(
            is_not_null("f"),
            QueryExpr::Null {
                field: "f".to_string(),
                is_null: false
            }
        );
        assert_eq!(
            json_key("meta", "k", "==", 1),
            QueryExpr::Json {
                field: "meta".to_string(),
                key: "k".to_string(),
                operator: "==".to_string(),
                value: json!(1),
            }
        );
        assert_eq!(
            array_index("tags", 0, "==", "x"),
            QueryExpr::Array {
                field: "tags".to_string(),
                index: Some(0),
                operator: "==".to_string(),
                value: json!("x"),
            }
        );
    }

    #[test]
    fn wildcard_match_defaults_are_the_callers() {
        // base.py:231 — upstream's default operator is `"wildcard"`, supplied
        // by the caller here.
        assert_eq!(
            wildcard_match("f", "a*", "wildcard"),
            QueryExpr::Range {
                field: "f".to_string(),
                operator: "wildcard".to_string(),
                value: json!("a*"),
            }
        );
    }

    #[test]
    fn match_expr_defaults_to_exact() {
        // base.py:185 — `match_mode` defaults to `"exact"`.
        assert_eq!(MatchMode::default(), MatchMode::Exact);
        assert_eq!(MatchMode::default().as_str(), "exact");
        assert_eq!(MatchMode::Prefix.as_str(), "prefix");
    }
}
