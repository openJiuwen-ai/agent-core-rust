//! Condition components — Rust port of
//! `openjiuwen/core/workflow/components/condition/` (v0.1.19).
//!
//! A condition answers one yes/no question per evaluation, and that answer
//! decides whether a branch runs or a loop takes another turn. Upstream the
//! package has six modules; here they are:
//!
//! - [`condition`] (C29) — `condition.py`: the [`Condition`] trait,
//!   [`CondResult`] (Python's tuple-returning `invoke`), [`FuncCondition`] and
//!   [`AlwaysTrue`].
//! - [`array`] (C29) — `array.py`: [`ArrayCondition`] (arrays via
//!   `input_schema`) and [`ArrayConditionInSession`] (pre-resolved,
//!   pre-validated arrays).
//! - [`number`] (C29) — `number.py`: [`NumberCondition`] and
//!   [`NumberConditionInSession`] — "is the loop index still below the limit?".
//! - [`expression`] (C29) — `expression.py`: [`ExpressionCondition`], the
//!   string dialect (`${path} > 5 && len(${list}) > 0`).
//! - [`python_values`] (C29) — the Python value semantics the expression
//!   evaluator needs (`True != 1`, floor modulo, `**` guards, safe `len`…).
//!   Not in Python's package layout: upstream gets these for free from the
//!   interpreter.
//! - [`testing`] — test doubles shared by the four modules above.
//!
//! # The dialect is parsed, not rewritten (design D8)
//!
//! Python preprocesses the expression into Python source (literal
//! placeholders, `${x}` → `var_N`) and then hands it to `ast.parse`. Rust has
//! no `ast`, so [`expression.pest`](expression.pest) recognises the dialect
//! directly through `pest`. See [`expression`]'s module docs for what that
//! changes, and `python_values` for the value-level divergences.

pub mod array;
pub mod condition;
pub mod expression;
pub mod number;
pub mod python_values;

#[cfg(test)]
pub(crate) mod testing;

pub use array::{ArrayCondition, ArrayConditionInSession, DEFAULT_MAX_LOOP_NUMBER};
pub use condition::{condition_error, AlwaysTrue, CondResult, Condition, FuncCondition};
pub use expression::ExpressionCondition;
pub use number::{NumberCondition, NumberConditionInSession};
