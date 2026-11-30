//! Python value semantics for the condition dialect — the `serde_json::Value`
//! ↔ Python object-model correspondence the expression evaluator needs.
//!
//! `ExpressionCondition` (see [`super::expression`]) evaluates a JSON value
//! model with **Python's** operators, so every operation the dialect supports
//! has to answer the same question Python's built-ins do (type name in an error
//! message, `==` between an int and a float, `-7 % 2 == 1`, …). This module
//! holds those rules in one place instead of scattering them through the
//! evaluator.
//!
//! # Divergences from Python (documented once, here)
//!
//! - **Tuples are lists.** `serde_json` has one sequence type, so a Python
//!   `(1, 2)` and `[1, 2]` are both JSON arrays: `type_name` says `"list"`, and
//!   `(1, 2) == [1, 2]` is `true` here where Python says `False`.
//! - **`True != 1`.** Python's `bool` is an `int` subclass, so `True == 1`.
//!   Rust keeps `Bool` and `Number` distinct in [`equal`].
//! - **Integers beyond `i64`/`u64` become floats.** Python has bignums;
//!   [`Num::to_value`] falls back to `f64` when an intermediate result leaves
//!   the 64-bit range (the dialect's own guards cap the exponents that could
//!   get there).
//! - **`NaN`/`±inf` become `null`.** JSON numbers cannot carry them; Python
//!   floats can (`1e400` parses to `inf`).
//! - **No lexicographic sequence ordering.** Python compares lists and tuples
//!   element-wise; [`ordering`] only orders numbers, strings and bools.

use std::cmp::Ordering;

use serde_json::{Number, Value};

use crate::common::constants::MAX_COLLECTION_SIZE;

/// Why a Python-level operation failed, in the two flavours the evaluator
/// distinguishes.
///
/// Python's evaluator raises two different things: a *plain* exception
/// (`TypeError`, `ZeroDivisionError`, `IndexError`, …) which `_evaluate_ast`
/// catches and re-raises as `error evaluating AST: <msg>`
/// (`expression.py:298-303`), and a `build_error(EXPRESSION_EVAL_ERROR, …)`
/// guardrail which `except BaseError: raise` passes through untouched
/// (`expression.py:296-297`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PyFailure {
    /// A plain Python exception — wrapped as `error evaluating AST: <msg>`.
    Exception(String),
    /// A guardrail that already built its `EXPRESSION_EVAL_ERROR` — re-raised
    /// with the message untouched.
    GuardError(String),
}

/// Python's `int` / `float` distinction, kept exact where it fits in `i128`.
///
/// `serde_json::Number` alone cannot tell `2` from `2.0` across all operations
/// (`2 == 2.0` must hold, `2 / 2` must not be an `int`), so arithmetic works on
/// this enum and converts back with [`Num::to_value`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Num {
    Int(i128),
    Float(f64),
}

/// A JSON number as a Python integer, when it is one.
pub(crate) fn as_int(n: &Number) -> Option<i128> {
    n.as_i64()
        .map(i128::from)
        .or_else(|| n.as_u64().map(i128::from))
}

/// A whole JSON value as a Python integer, when it is one (floats excluded).
pub(crate) fn as_int_exact(v: &Value) -> Option<i128> {
    match v {
        Value::Number(n) => as_int(n),
        _ => None,
    }
}

/// A finite `f64` as a JSON value; `NaN`/`±inf` become `null` (module doc).
pub(crate) fn json_f64(f: f64) -> Value {
    Number::from_f64(f)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

impl Num {
    pub(crate) fn from_value(v: &Value) -> Option<Num> {
        match v {
            Value::Number(n) => Num::from_number(n),
            _ => None,
        }
    }

    pub(crate) fn from_number(n: &Number) -> Option<Num> {
        match as_int(n) {
            Some(i) => Some(Num::Int(i)),
            None => n.as_f64().map(Num::Float),
        }
    }

    pub(crate) fn to_value(self) -> Value {
        match self {
            Num::Float(f) => json_f64(f),
            Num::Int(i) => match i64::try_from(i) {
                Ok(v) => Value::from(v),
                Err(_) => match u64::try_from(i) {
                    Ok(v) => Value::from(v),
                    Err(_) => json_f64(i as f64),
                },
            },
        }
    }

    pub(crate) fn as_f64(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }

    pub(crate) fn is_zero(self) -> bool {
        match self {
            Num::Int(i) => i == 0,
            Num::Float(f) => f == 0.0,
        }
    }

    /// The integral value, when this is a Python `int` (floats are not
    /// integers to `_evaluate_bin_op`'s repetition guard, `expression.py:334`).
    pub(crate) fn as_int_exact(self) -> Option<i128> {
        match self {
            Num::Int(i) => Some(i),
            Num::Float(_) => None,
        }
    }
}

/// Python `type(value).__name__`, as used in the evaluator's error messages.
pub(crate) fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) => match as_int(n) {
            Some(_) => "int",
            None => "float",
        },
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn numbers_equal(x: &Number, y: &Number) -> bool {
    match (as_int(x), as_int(y)) {
        (Some(a), Some(b)) => a == b,
        _ => x.as_f64() == y.as_f64(),
    }
}

/// Python `==`. Structural, recursive, and numeric across `int`/`float`
/// (module doc lists what it does *not* do: `True == 1`, tuple/list identity).
pub(crate) fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => numbers_equal(x, y),
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| equal(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).map(|w| equal(v, w)).unwrap_or(false))
        }
        _ => false,
    }
}

/// Python ordering for the comparable scalar pairs; `None` where Python raises
/// `TypeError` (`'a' < 1`).
pub(crate) fn ordering(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (Num::from_number(x)?, Num::from_number(y)?);
            match (x, y) {
                (Num::Int(i), Num::Int(j)) => Some(i.cmp(&j)),
                _ => x.as_f64().partial_cmp(&y.as_f64()),
            }
        }
        (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
        (Value::Bool(x), Value::Bool(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

/// Python `len(value)` for the sized types; `None` where Python's `len` raises
/// `TypeError` (the caller decides how to report it).
pub(crate) fn length(v: &Value) -> Option<usize> {
    match v {
        Value::String(s) => Some(s.chars().count()),
        Value::Array(a) => Some(a.len()),
        Value::Object(o) => Some(o.len()),
        _ => None,
    }
}

/// `_safe_len` (`expression.py:161`): `None` counts as empty, anything without
/// a length is a guardrail error.
pub(crate) fn safe_len(v: &Value) -> Result<usize, PyFailure> {
    if v.is_null() {
        return Ok(0);
    }
    length(v).ok_or_else(|| {
        PyFailure::GuardError(format!(
            "len() operate on non-sequence value of type {}",
            type_name(v)
        ))
    })
}

/// `_safe_is_empty` (`expression.py:170`): `None` is empty, numbers and bools
/// are rejected, oversized collections are rejected, anything else without a
/// length is treated as non-empty.
pub(crate) fn safe_is_empty(v: &Value) -> Result<bool, PyFailure> {
    match v {
        Value::Null => return Ok(true),
        Value::Bool(_) | Value::Number(_) => {
            return Err(PyFailure::GuardError(format!(
                "cannot check emptiness of {} type",
                type_name(v)
            )))
        }
        _ => {}
    }
    match length(v) {
        None => Ok(false),
        Some(len) => {
            if len > MAX_COLLECTION_SIZE as usize {
                return Err(PyFailure::GuardError(format!(
                    "collection size exceeds maximum allowed size of {MAX_COLLECTION_SIZE}"
                )));
            }
            Ok(len == 0)
        }
    }
}

/// `not _safe_is_empty(value)` (`expression.py:189`).
pub(crate) fn safe_is_not_empty(v: &Value) -> Result<bool, PyFailure> {
    safe_is_empty(v).map(|empty| !empty)
}

/// `left in right` for the pairs Python accepts (`expression.py:412-421`).
pub(crate) fn py_in(needle: &Value, haystack: &Value) -> Option<bool> {
    match (needle, haystack) {
        (Value::String(n), Value::String(h)) => Some(h.contains(n.as_str())),
        (_, Value::Array(items)) => Some(items.iter().any(|item| equal(needle, item))),
        (Value::String(n), Value::Object(o)) => Some(o.contains_key(n.as_str())),
        (Value::Number(n), Value::Object(o)) => {
            Some(o.contains_key(a_int_key(n).as_str()))
        }
        _ => None,
    }
}

fn a_int_key(n: &Number) -> String {
    match as_int(n) {
        Some(i) => i.to_string(),
        None => n.to_string(),
    }
}

// ---- operators ----

fn binop_type_error(op: &str, a: &Value, b: &Value) -> String {
    format!(
        "unsupported operand type(s) for {op}: '{}' and '{}'",
        type_name(a),
        type_name(b)
    )
}

fn num_add(x: Num, y: Num) -> Num {
    match (x, y) {
        (Num::Int(i), Num::Int(j)) => match i.checked_add(j) {
            Some(v) => Num::Int(v),
            None => Num::Float(i as f64 + j as f64),
        },
        _ => Num::Float(x.as_f64() + y.as_f64()),
    }
}

fn num_sub(x: Num, y: Num) -> Num {
    match (x, y) {
        (Num::Int(i), Num::Int(j)) => match i.checked_sub(j) {
            Some(v) => Num::Int(v),
            None => Num::Float(i as f64 - j as f64),
        },
        _ => Num::Float(x.as_f64() - y.as_f64()),
    }
}

fn num_mul(x: Num, y: Num) -> Num {
    match (x, y) {
        (Num::Int(i), Num::Int(j)) => match i.checked_mul(j) {
            Some(v) => Num::Int(v),
            None => Num::Float(i as f64 * j as f64),
        },
        _ => Num::Float(x.as_f64() * y.as_f64()),
    }
}

/// Python `+` (`expression.py:328`): numbers add, strings concatenate, lists
/// concatenate; everything else is a `TypeError`.
pub(crate) fn add(a: &Value, b: &Value) -> Result<Value, PyFailure> {
    if let (Some(x), Some(y)) = (Num::from_value(a), Num::from_value(b)) {
        return Ok(num_add(x, y).to_value());
    }
    match (a, b) {
        (Value::String(x), Value::String(y)) => Ok(Value::String(format!("{x}{y}"))),
        (Value::Array(x), Value::Array(y)) => {
            let mut out = x.clone();
            out.extend(y.iter().cloned());
            Ok(Value::Array(out))
        }
        _ => Err(PyFailure::Exception(binop_type_error("+", a, b))),
    }
}

/// Python `-` (`expression.py:330`).
pub(crate) fn sub(a: &Value, b: &Value) -> Result<Value, PyFailure> {
    match (Num::from_value(a), Num::from_value(b)) {
        (Some(x), Some(y)) => Ok(num_sub(x, y).to_value()),
        _ => Err(PyFailure::Exception(binop_type_error("-", a, b))),
    }
}

/// Python `*` (`expression.py:332`), including the collection-size guardrail
/// the dialect adds for sequence repetition.
pub(crate) fn mul(a: &Value, b: &Value) -> Result<Value, PyFailure> {
    if let (Some(x), Some(y)) = (Num::from_value(a), Num::from_value(b)) {
        return Ok(num_mul(x, y).to_value());
    }
    // `[0] * 1000000000` — Python checks `len(left) * right` before building
    // the list (both orders), `expression.py:334-347`.
    match (a, b) {
        (Value::Array(items), other) | (other, Value::Array(items)) => {
            let times = repeat_count(other, a, b)?;
            guard_repeat(items.len(), times, true)?;
            let mut out: Vec<Value> = Vec::with_capacity(items.len().saturating_mul(times));
            for _ in 0..times {
                out.extend(items.iter().cloned());
            }
            Ok(Value::Array(out))
        }
        (Value::String(s), other) | (other, Value::String(s)) => {
            let times = repeat_count(other, a, b)?;
            let chars: Vec<char> = s.chars().collect();
            // Python's guard covers list/tuple only; a huge string repeat is a
            // MemoryError there. Rust applies the same ceiling and reports it as
            // a plain evaluation failure (module doc).
            guard_repeat(chars.len(), times, false)?;
            let mut out = String::with_capacity(chars.len().saturating_mul(times));
            for _ in 0..times {
                out.extend(chars.iter());
            }
            Ok(Value::String(out))
        }
        _ => Err(PyFailure::Exception(binop_type_error("*", a, b))),
    }
}

/// The repetition count: Python requires an `int` (a float operand is a
/// `TypeError`), and a negative count yields an empty sequence.
fn repeat_count(v: &Value, a: &Value, b: &Value) -> Result<usize, PyFailure> {
    match Num::from_value(v).and_then(Num::as_int_exact) {
        Some(i) if i < 0 => Ok(0),
        Some(i) => usize::try_from(i).map_err(|_| {
            PyFailure::Exception(format!(
                "repetition count {i} exceeds the addressable size"
            ))
        }),
        None => Err(PyFailure::Exception(binop_type_error("*", a, b))),
    }
}

fn guard_repeat(len: usize, times: usize, guarded: bool) -> Result<(), PyFailure> {
    if len.saturating_mul(times) > MAX_COLLECTION_SIZE as usize {
        let msg = format!(
            "operation would create collection exceeding maximum size of {MAX_COLLECTION_SIZE}"
        );
        return Err(if guarded {
            PyFailure::GuardError(msg)
        } else {
            PyFailure::Exception(msg)
        });
    }
    Ok(())
}

/// Python `/` (`expression.py:349`) — always true division.
pub(crate) fn div(a: &Value, b: &Value) -> Result<Value, PyFailure> {
    match (Num::from_value(a), Num::from_value(b)) {
        (Some(x), Some(y)) => {
            if y.is_zero() {
                return Err(PyFailure::Exception("division by zero".to_string()));
            }
            Ok(Num::Float(x.as_f64() / y.as_f64()).to_value())
        }
        _ => Err(PyFailure::Exception(binop_type_error("/", a, b))),
    }
}

/// Python `%` (`expression.py:351`) — the result carries the divisor's sign.
pub(crate) fn modulo(a: &Value, b: &Value) -> Result<Value, PyFailure> {
    match (Num::from_value(a), Num::from_value(b)) {
        (Some(x), Some(y)) => {
            if y.is_zero() {
                return Err(PyFailure::Exception(
                    match x {
                        Num::Int(_) => "integer modulo by zero",
                        Num::Float(_) => "float modulo",
                    }
                    .to_string(),
                ));
            }
            Ok(match (x, y) {
                (Num::Int(i), Num::Int(j)) => {
                    let r = i % j;
                    if r != 0 && (r < 0) != (j < 0) {
                        Num::Int(r + j)
                    } else {
                        Num::Int(r)
                    }
                }
                _ => {
                    let (x, y) = (x.as_f64(), y.as_f64());
                    Num::Float(x - (x / y).floor() * y)
                }
            }
            .to_value())
        }
        _ => Err(PyFailure::Exception(binop_type_error("%", a, b))),
    }
}

/// Python `**` (`expression.py:353`), including the exponent guardrail.
pub(crate) fn pow(a: &Value, b: &Value) -> Result<Value, PyFailure> {
    match (Num::from_value(a), Num::from_value(b)) {
        (Some(x), Some(y)) => {
            if y.as_f64() > 100.0 {
                return Err(PyFailure::GuardError(
                    "exponent too large in power operation".to_string(),
                ));
            }
            Ok(match (x, y) {
                (Num::Int(base), Num::Int(exp)) if exp >= 0 => {
                    match u32::try_from(exp).ok().and_then(|e| base.checked_pow(e)) {
                        Some(v) => Num::Int(v),
                        None => Num::Float((base as f64).powf(exp as f64)),
                    }
                }
                _ => Num::Float(x.as_f64().powf(y.as_f64())),
            }
            .to_value())
        }
        _ => Err(PyFailure::Exception(binop_type_error("**", a, b))),
    }
}

/// Python unary `-` (`expression.py:309`).
pub(crate) fn neg(v: &Value) -> Result<Value, PyFailure> {
    match Num::from_value(v) {
        Some(Num::Int(i)) => Ok(match i.checked_neg() {
            Some(v) => Num::Int(v),
            None => Num::Float(-(i as f64)),
        }
        .to_value()),
        Some(Num::Float(f)) => Ok(Num::Float(-f).to_value()),
        None => Err(PyFailure::Exception(format!(
            "bad operand type for unary -: '{}'",
            type_name(v)
        ))),
    }
}

/// Python unary `+` (`expression.py:311`).
pub(crate) fn pos(v: &Value) -> Result<Value, PyFailure> {
    match Num::from_value(v) {
        Some(n) => Ok(n.to_value()),
        None => Err(PyFailure::Exception(format!(
            "bad operand type for unary +: '{}'",
            type_name(v)
        ))),
    }
}

/// Python's negative-index normalisation for `value[index]`.
pub(crate) fn normalise_index(index: i128, len: usize) -> Option<usize> {
    let len = len as i128;
    let idx = if index < 0 { index + len } else { index };
    if idx < 0 || idx >= len {
        None
    } else {
        usize::try_from(idx).ok()
    }
}

/// Python's slice bounds for a container of `len` items
/// (`slice.indices`): clamped, sign-aware, with a default step of 1.
///
/// Returned **signed** because a negative step's stop is `-1` (one past the
/// first element); the caller walks `start`, `start + step`, … while the bound
/// holds, exactly like Python's slice loop.
pub(crate) fn slice_bounds(
    len: usize,
    lower: Option<i128>,
    upper: Option<i128>,
    step: Option<i128>,
) -> Result<(i128, i128, i128), PyFailure> {
    let step = step.unwrap_or(1);
    if step == 0 {
        return Err(PyFailure::Exception("slice step cannot be zero".to_string()));
    }
    let len = len as i128;
    let clamp = |i: i128| {
        if i < 0 {
            i + len
        } else {
            i
        }
    };
    let (start, stop) = if step > 0 {
        (
            lower.map(clamp).unwrap_or(0).clamp(0, len),
            upper.map(clamp).unwrap_or(len).clamp(0, len),
        )
    } else {
        (
            lower.map(clamp).unwrap_or(len - 1).clamp(-1, len - 1),
            upper.map(clamp).unwrap_or(-1).clamp(-1, len - 1),
        )
    };
    Ok((start, stop, step))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn python_equality_across_int_and_float() {
        assert!(equal(&json!(2), &json!(2.0)));
        assert!(equal(&json!([1, 2]), &json!([1.0, 2.0])));
        assert!(equal(&json!({"a": 1}), &json!({"a": 1.0})));
        assert!(!equal(&json!(true), &json!(1))); // documented divergence
        assert!(!equal(&json!(null), &json!(0)));
        assert!(!equal(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
    }

    #[test]
    fn python_modulo_keeps_the_divisor_sign() {
        assert_eq!(modulo(&json!(-7), &json!(2)).expect("mod"), json!(1));
        assert_eq!(modulo(&json!(7), &json!(-2)).expect("mod"), json!(-1));
        assert_eq!(modulo(&json!(7), &json!(2)).expect("mod"), json!(1));
        assert_eq!(modulo(&json!(7.5), &json!(2)).expect("mod"), json!(1.5));
    }

    #[test]
    fn true_division_and_repetition_guards() {
        assert_eq!(div(&json!(7), &json!(2)).expect("div"), json!(3.5));
        assert!(matches!(
            div(&json!(1), &json!(0)),
            Err(PyFailure::Exception(m)) if m == "division by zero"
        ));
        assert_eq!(mul(&json!([1, 2]), &json!(2)).expect("mul"), json!([1, 2, 1, 2]));
        assert!(matches!(
            mul(&json!([0]), &json!(1_000_000_000)),
            Err(PyFailure::GuardError(_))
        ));
    }

    #[test]
    fn power_guard_and_int_results() {
        assert_eq!(pow(&json!(2), &json!(10)).expect("pow"), json!(1024));
        assert_eq!(pow(&json!(2), &json!(-1)).expect("pow"), json!(0.5));
        assert!(matches!(
            pow(&json!(2), &json!(1000)),
            Err(PyFailure::GuardError(m)) if m == "exponent too large in power operation"
        ));
    }

    #[test]
    fn emptiness_and_length_follow_safe_is_empty() {
        assert!(safe_is_empty(&json!(null)).expect("null"));
        assert!(safe_is_empty(&json!([])).expect("empty list"));
        assert!(!safe_is_empty(&json!([1])).expect("list"));
        assert!(matches!(
            safe_is_empty(&json!(1)),
            Err(PyFailure::GuardError(m)) if m == "cannot check emptiness of int type"
        ));
        assert!(matches!(
            safe_len(&json!(1)),
            Err(PyFailure::GuardError(_))
        ));
        assert_eq!(safe_len(&json!(null)).expect("none"), 0);
        assert_eq!(safe_len(&json!("abc")).expect("str"), 3);
    }

    #[test]
    fn membership_mirrors_python_in() {
        assert_eq!(py_in(&json!(1), &json!([1, 2])), Some(true));
        assert_eq!(py_in(&json!(4), &json!([1, 2])), Some(false));
        assert_eq!(py_in(&json!("b"), &json!("abc")), Some(true));
        assert_eq!(py_in(&json!("a"), &json!({"a": 1})), Some(true));
        assert_eq!(py_in(&json!(1), &json!(5)), None);
    }

    #[test]
    fn slice_bounds_match_python_indices() {
        assert_eq!(slice_bounds(3, None, None, None).expect("all"), (0, 3, 1));
        assert_eq!(slice_bounds(3, Some(1), None, None).expect("1:"), (1, 3, 1));
        assert_eq!(
            slice_bounds(10, Some(-2), None, None).expect("-2:"),
            (8, 10, 1)
        );
        assert_eq!(
            slice_bounds(3, None, None, Some(-1)).expect("rev"),
            (2, -1, -1)
        );
        assert_eq!(slice_bounds(100, Some(0), Some(2000), None).expect("0:2000"), (0, 100, 1));
        assert!(matches!(
            slice_bounds(3, None, None, Some(0)),
            Err(PyFailure::Exception(_))
        ));
    }
}
