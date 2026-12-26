//! Expression condition — Rust port of
//! `openjiuwen/core/workflow/components/condition/expression.py` (v0.1.19).
//!
//! # How Python does it, and what replaces it (design D8)
//!
//! Python evaluates the string dialect in three stages:
//!
//! 1. `convert_condition` rewrites the dialect into Python syntax (`&&` → `and`,
//!    `length(` → `len(`, `not_in` → `not in`, `\btrue\b` → `True`, …) with
//!    string literals pulled out into `__STRING_LITERAL_n__` placeholders so the
//!    rewrite cannot reach inside them (`expression.py:131-158`).
//! 2. every `${path}` is masked into `var_N` and bound in a `runtime` dict
//!    (`expression.py:66-97`).
//! 3. the result is handed to `ast.parse(mode='eval')` and walked by hand
//!    (`_evaluate_ast`, `expression.py:261-303`), with
//!    `_check_ast_depth` (`expression.py:192-258`) and a battery of guards
//!    (length, collection size, exponent, dunder, sensitive attributes).
//!
//! Rust has no `ast`, so **all of stage 1 and 2 is replaced by one PEG grammar**
//! ([`expression.pest`](expression.pest), via `pest`) that recognises the
//! dialect directly, and stage 3 ships as a small `Expr` tree plus [`eval`].
//! There is no rewriting and no masking, so the dialect is parsed once and
//! `${...}` never passes through a text substitution — which is exactly what the
//! upstream `is_false_alarm` bug (`expression.py:18-21`) is about.
//!
//! The accepted token set is the closed set documented in design §9.1:
//! operators `&& || ! == != < <= > >= in not_in is is_not + - * / % ** ( )`,
//! literals `true false None` / numbers / quoted strings / `[list]` / `(tuple)`
//! / `{dict}`, references `${path.to.value}` and the calls `len` / `length` /
//! `is_empty` / `is_not_empty` (plus the runtime table's own
//! `_safe_is_empty` / `_safe_is_not_empty` / `bool` / `sum`). Python's `ast`
//! *also* accepts whatever Python syntax parses — `// << >> | ^ & ~`, set
//! literals, comprehensions, hex/imaginary numbers — and the dialect keeps
//! accepting them as identifiers, which then fail as `name ... is not defined`.
//! `!` is the one addition: Python's rewrite has no `!` rule (it is a
//! `SyntaxError` there), the design's closed set lists it as `not`.
//!
//! A construct Python parses but `_evaluate_ast` has no arm for (a
//! comprehension, a set literal, `lambda`, a keyword argument, f-strings) is
//! an `EXPRESSION_SYNTAX_ERROR` here and an `EXPRESSION_EVAL_ERROR`
//! (`unsupported AST node type: …`) upstream. Both are `BaseError`s; the
//! dialect's documented surface excludes all of them.
//!
//! # Divergences from Python
//!
//! - **Verified never-masked strings.** `${a}` inside a quoted string is string
//!   content here. Python's stage 2 masks it *after* stage 1 restored the
//!   literals, so `"${a}" == 'x'` corrupts the literal upstream (`:76-77`).
//! - **`is` / `is not` compare by value** (plus `None`/`bool`/`str`/number
//!   identity for the scalar cases). JSON has no object identity; the dialect
//!   only ever uses `is` against `None`.
//! - **A bare runtime callable is not a value.** `len == 1` returns `False` in
//!   Python (a function object compared to an int); Rust has no function value,
//!   so a bare `len`/`length`/`is_empty`/… reports
//!   `name '<x>' is not a value …`. A *call* to an unknown name still reports
//!   Python's `name '<x>' is not defined`, in the same order Python does
//!   (`_evaluate_name` runs before `_evaluate_call`'s callable check).
//! - **Attribute access is JSON-object member access.** Python's `getattr`
//!   reaches a dict's methods (`${d}.keys`); Rust resolves members only, and
//!   reports Python's hardcoded `'dict' object has no attribute '<attr>'`
//!   when a member is missing.
//! - **Tuples are lists, dict keys are strings, big ints become floats,
//!   `NaN`/`inf` become `null`, `True != 1`** — see
//!   [`super::python_values`], which owns the whole value model.
//! - **Parsing runs on its own thread, behind two Rust-only caps.** pest's
//!   generated parser needs ~20 KiB of stack per recursive rule in an
//!   unoptimized build (measured: a trivial expression ≈ 0.4 MiB, 55 nested
//!   groups ≈ 16 MiB), and a stack overflow *aborts the process* rather than
//!   raising — so [`parse`] parses on a dedicated thread with
//!   [`PARSE_STACK_SIZE`] of stack, and rejects up front any expression with
//!   more than [`MAX_PARSE_NESTING`] bracket levels or [`MAX_PARSE_UNARY`]
//!   unary operators (`MAX_EXPRESSION_LENGTH` alone still admits ~2500 nested
//!   groups, and the brackets-only count misses `!!!!…` entirely). Both
//!   rejections are `EXPRESSION_EVAL_ERROR` — the same *kind* of failure Python
//!   reports there (`RecursionError` inside the evaluator's catch-all,
//!   `expression.py:298-303`), with a message of ours, since Python's own limit
//!   is an unnamed recursion budget rather than a fixed cap.
//! - **`_evaluate_compare` does not advance its left operand**
//!   (`expression.py:386-392`): `a < b < c` tests `a < b` and then `a < c`. An
//!   upstream quirk, kept.
//! - **Errors carry the same text.** Guardrails render
//!   `expression evaluation error, reason: <msg>`; raw Python exceptions get the
//!   evaluator's `error evaluating AST: <msg>` prefix (`expression.py:298-303`).
//!   `trace_info`'s object shape is unchanged, but its `inputs` keys are still
//!   the full `${path}` matches.

use std::collections::HashMap;
use std::sync::Arc;

use pest::iterators::Pair;
use pest::Parser;
use pest_derive::Parser;
use serde_json::{json, Map, Value};

use crate::common::constants::{MAX_AST_DEPTH, MAX_COLLECTION_SIZE, MAX_EXPRESSION_LENGTH};
use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::session::internal::BaseSession;

use crate::workflow::base::is_truthy;
use crate::workflow::components::condition::condition::{CondResult, Condition};
use crate::workflow::components::condition::python_values as pv;

/// The PEG parser for `expression.pest`.
#[derive(Parser)]
#[grammar = "workflow/components/condition/expression.pest"]
struct ExpressionParser;

/// The stack the parser runs on.
///
/// pest's generated parser is recursive descent, and in a debug build it burns
/// ~20 KiB of stack per rule (measured: a trivial expression ≈ 0.4 MiB, 55
/// nested groups ≈ 16 MiB, 800 chained `!` ≈ 16 MiB) — far past the 2 MiB a
/// thread gets by default. [`parse`] therefore always parses on a thread of its
/// own. The two caps below bound the recursion to ~40 MiB of this (100 levels ×
/// ~320 KiB + 400 operators × ~20 KiB), leaving the rest as headroom for a
/// compiler or pest version that lays frames out less compactly. The stack is
/// reserved, not committed: only the pages actually touched count against
/// memory.
const PARSE_STACK_SIZE: usize = 64 * 1024 * 1024;

/// `_MAX_PARSE_NESTING`: the deepest bracket nesting [`parse`] will attempt
/// (~100 levels ≈ 32 MiB of the parse stack).
///
/// See the module docs — this is the Rust-only stand-in for the point where
/// Python's own parser raises `RecursionError`. It must stay well above
/// `MAX_AST_DEPTH` (50): `test_condition.py`'s 55-deep expression has to
/// *parse* so that the ordinary depth guard in [`check_depth`] can reject it
/// with Python's own message.
const MAX_PARSE_NESTING: usize = 100;

/// The most unary operators [`parse`] will accept (~400 ≈ 8 MiB).
///
/// Each unary operator recurses (`not_expr` → `not_expr`, `unary` → `unary`),
/// so a long enough chain is the second way an expression can exhaust the
/// parse stack — and a scan that only counts brackets cannot see `!!!!…` at
/// all. As with [`MAX_PARSE_NESTING`], the cap sits above the depth guard's
/// `MAX_AST_DEPTH` on purpose: the point is to survive the parse long enough
/// for the guard to report its own error.
const MAX_PARSE_UNARY: usize = 400;

// ============================== the AST =====================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnaryOp {
    Neg,
    Pos,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mult,
    Div,
    Mod,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoolOp {
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CmpOp {
    Eq,
    NotEq,
    Lt,
    LtE,
    Gt,
    GtE,
    Is,
    IsNot,
    In,
    NotIn,
}

impl CmpOp {
    fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::NotEq => "!=",
            CmpOp::Lt => "<",
            CmpOp::LtE => "<=",
            CmpOp::Gt => ">",
            CmpOp::GtE => ">=",
            CmpOp::Is => "is",
            CmpOp::IsNot => "is not",
            CmpOp::In => "in",
            CmpOp::NotIn => "not in",
        }
    }
}

/// A subscript: a single index or Python's three-part slice.
#[derive(Clone, Debug, PartialEq)]
enum Sub {
    Index(Box<Expr>),
    Slice {
        lower: Option<Box<Expr>>,
        upper: Option<Box<Expr>>,
        step: Option<Box<Expr>>,
    },
}

/// The parsed dialect — the Rust twin of the `ast` node types
/// `_evaluate_ast` dispatches on (`expression.py:261-295`).
#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Const(Value),
    VarRef(String),
    Name(String),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Bool(BoolOp, Vec<Expr>),
    Compare(Box<Expr>, Vec<CmpOp>, Vec<Expr>),
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    Dict(Vec<(Expr, Expr)>),
    Subscript(Box<Expr>, Sub),
    Attribute(Box<Expr>, String),
    Call(Box<Expr>, Vec<Expr>),
}

// ============================ error constructors ============================

/// `build_error(EXPRESSION_EVAL_ERROR, error_msg=…)` — a guardrail, re-raised
/// unwrapped by `except BaseError: raise` (`expression.py:120-122`).
fn eval_error(msg: impl Into<String>) -> BaseError {
    build_error_with_kv(
        StatusCode::ExpressionEvalError,
        "",
        &[("error_msg", json!(msg.into()))],
    )
}

/// A plain Python exception on its way out of `_evaluate_ast`
/// (`expression.py:298-303`).
fn ast_error(msg: impl Into<String>) -> BaseError {
    eval_error(format!("error evaluating AST: {}", msg.into()))
}

/// `build_error(EXPRESSION_SYNTAX_ERROR, error_msg=str(e))`.
fn syntax_error(msg: impl Into<String>) -> BaseError {
    build_error(StatusCode::ExpressionSyntaxError, msg.into())
}

// ================================ the parser ================================

/// Parse the dialect, or fail with `EXPRESSION_SYNTAX_ERROR`.
///
/// The parse runs on a thread of its own with [`PARSE_STACK_SIZE`] of stack:
/// a stack overflow in a child thread aborts the whole process (there is no
/// way to catch it), so neither the caller's stack nor a default 2 MiB thread
/// stack is a safe place for an untrusted expression. The two recursion
/// drivers an expression can push on are counted and capped first, so the
/// fixed stack cannot be exhausted.
fn parse(expression: &str) -> Result<Expr, BaseError> {
    let counted = scan_recursion(expression);
    if counted.brackets > MAX_PARSE_NESTING || counted.unary > MAX_PARSE_UNARY {
        return Err(parse_depth_error(&counted));
    }
    let source = expression.to_string();
    let worker = std::thread::Builder::new()
        .name("jiuwen-expr-parse".to_string())
        .stack_size(PARSE_STACK_SIZE)
        .spawn(move || parse_source(&source))
        .map_err(|e| eval_error(format!("could not start the expression parser thread: {e}")))?;
    match worker.join() {
        Ok(result) => result,
        // The parser itself never panics on user input; a panic here is a bug,
        // but a library may not let it escape as an abort.
        Err(_) => Err(eval_error("the expression parser panicked")),
    }
}

/// The parse, on [`PARSE_STACK_SIZE`] of stack.
fn parse_source(expression: &str) -> Result<Expr, BaseError> {
    let mut pairs = ExpressionParser::parse(Rule::expression, expression)
        .map_err(|e| syntax_error(e.to_string()))?;
    let top = pairs
        .next()
        .ok_or_else(|| syntax_error("empty expression"))?;
    let body = top
        .into_inner()
        .next()
        .ok_or_else(|| syntax_error("missing expression body"))?;
    build(body)
}

/// The rejection for an expression over either parse cap.
///
/// Not a syntax error upstream: Python's parser dies on depth (or on operator
/// nesting), which the evaluator's catch-all reports as an *evaluation* error.
fn parse_depth_error(counted: &Recursion) -> BaseError {
    if counted.brackets > MAX_PARSE_NESTING {
        eval_error(format!(
            "expression nesting is too deep to parse (maximum allowed nesting is {MAX_PARSE_NESTING})"
        ))
    } else {
        eval_error(format!(
            "expression has too many unary operators to parse (maximum allowed is {MAX_PARSE_UNARY})"
        ))
    }
}

/// How much parser recursion an expression can drive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Recursion {
    /// Deepest bracket nesting (`(`, `[`, `{`).
    brackets: usize,
    /// Unary operators (`!`, `not`, `-`, `+` in operand position).
    unary: usize,
}

/// Count the recursion drivers in `expression`.
///
/// The counts only have to be *upper bounds*: they gate a stack budget, so
/// anything ambiguous is counted. Strings and `${path}` references are leaf
/// tokens in the grammar, so their contents are skipped; of the operators only
/// the unary ones recurse, and `-`/`+` is unary exactly when the token before
/// it cannot end an operand — `1 + 1` is an iterative loop in the `additive`
/// rule, while `- -1` and `2 ** -1` recurse through `unary`.
fn scan_recursion(expression: &str) -> Recursion {
    let chars: Vec<char> = expression.chars().collect();
    let mut counted = Recursion::default();
    let mut depth = 0usize;
    // Whether the token just seen can be the left end of an operand — the
    // parser's own test for "this `-` is unary".
    let mut operand_ended = false;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            // Whitespace separates tokens; it never ends an operand.
            i += 1;
        } else if c == '"' || c == '\'' {
            i = skip_string(&chars, i, c);
            operand_ended = true;
        } else if c == '$' && chars.get(i + 1) == Some(&'{') {
            // `${path}` is one atomic token (`var_ref`), brackets included.
            i = skip_until(&chars, i + 2, '}');
            operand_ended = true;
        } else if c == '(' || c == '[' || c == '{' {
            depth += 1;
            counted.brackets = counted.brackets.max(depth);
            operand_ended = false;
            i += 1;
        } else if c == ')' || c == ']' || c == '}' {
            depth = depth.saturating_sub(1);
            operand_ended = true;
            i += 1;
        } else if c == '!' {
            // `!=` is one comparison operator; a bare `!` is `not` and recurses.
            let comparison = chars.get(i + 1) == Some(&'=');
            if !comparison {
                counted.unary += 1;
            }
            operand_ended = false;
            i += if comparison { 2 } else { 1 };
        } else if c == '+' || c == '-' {
            if !operand_ended {
                counted.unary += 1;
            }
            operand_ended = false;
            i += 1;
        } else if let Some((word, end)) = ident_at(&chars, i) {
            match word.as_str() {
                "not" => {
                    counted.unary += 1;
                    operand_ended = false;
                }
                // These put the parser back at the start of an operand.
                "and" | "or" | "in" | "is" => operand_ended = false,
                _ => operand_ended = true,
            }
            i = end;
        } else if c.is_ascii_digit() {
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_')
            {
                i += 1;
            }
            operand_ended = true;
        } else {
            // Any other operator or punctuation (`.` `:` `,` `*` `/` `%` `<`
            // `>` `=` `&` `|` `~`) leaves the parser at an operand start.
            operand_ended = false;
            i += 1;
        }
    }
    counted
}

/// The identifier starting at `at`, with the index just past it.
fn ident_at(chars: &[char], at: usize) -> Option<(String, usize)> {
    let first = *chars.get(at)?;
    if first != '_' && !first.is_ascii_alphabetic() {
        return None;
    }
    let mut end = at + 1;
    while end < chars.len() && (chars[end] == '_' || chars[end].is_ascii_alphanumeric()) {
        end += 1;
    }
    Some((chars[at..end].iter().collect(), end))
}

/// The index just past the quoted string starting at `start` (or the end of
/// the input, for an unterminated one — the parser reports that as a syntax
/// error).
fn skip_string(chars: &[char], start: usize, quote: char) -> usize {
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
        } else if chars[i] == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    chars.len()
}

/// The index just past the first `end` at or after `start`.
fn skip_until(chars: &[char], start: usize, end: char) -> usize {
    let mut i = start;
    while i < chars.len() && chars[i] != end {
        i += 1;
    }
    chars.len().min(i + 1)
}

/// The only child of a node the grammar guarantees is unary.
fn child<'i>(pair: &Pair<'i, Rule>) -> Result<Pair<'i, Rule>, BaseError> {
    let text = pair.as_str().to_string();
    pair.clone()
        .into_inner()
        .next()
        .ok_or_else(|| syntax_error(format!("missing operand in `{text}`")))
}

fn children<'i>(pair: &Pair<'i, Rule>) -> Vec<Pair<'i, Rule>> {
    pair.clone().into_inner().collect()
}

/// Whitespace-insensitive operator text: `is  not` and `is not` are one token,
/// and `not_in` stays distinguishable from `not in` only by its underscore.
fn op_text(pair: &Pair<'_, Rule>) -> String {
    pair.as_str().split_whitespace().collect()
}

fn build(pair: Pair<'_, Rule>) -> Result<Expr, BaseError> {
    let text = pair.as_str().to_string();
    match pair.as_rule() {
        // ---- pass-through wrappers ----
        Rule::expr | Rule::primary | Rule::literal => build(child(&pair)?),

        // ---- leaves ----
        Rule::var_ref => Ok(Expr::VarRef(text[2..text.len() - 1].to_string())),
        Rule::bool_lit => Ok(Expr::Const(Value::Bool(text != "false" && text != "False"))),
        Rule::none_lit => Ok(Expr::Const(Value::Null)),
        Rule::number => parse_number(&text).map(Expr::Const),
        Rule::string => Ok(Expr::Const(Value::String(unescape_string(&text)))),
        Rule::name => Ok(Expr::Name(text)),

        // ---- collections ----
        Rule::list_lit => Ok(Expr::List(
            children(&pair).into_iter().map(build).collect::<Result<_, _>>()?,
        )),
        Rule::paren => {
            // `()` -> the empty tuple; a `comma` child -> a tuple; otherwise a
            // plain group, whose value is the inner expression itself.
            let parts = children(&pair);
            let has_comma = parts.iter().any(|p| p.as_rule() == Rule::comma);
            let items = parts
                .iter()
                .filter(|p| p.as_rule() != Rule::comma)
                .map(|p| build(p.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            if has_comma {
                Ok(Expr::Tuple(items))
            } else {
                match items.into_iter().next() {
                    Some(inner) => Ok(inner),
                    None => Ok(Expr::Tuple(Vec::new())),
                }
            }
        }
        Rule::dict_lit => {
            let parts = children(&pair);
            if parts.len() % 2 != 0 {
                return Err(syntax_error(format!("malformed dict literal `{text}`")));
            }
            let mut pairs = Vec::with_capacity(parts.len() / 2);
            for chunk in parts.chunks(2) {
                pairs.push((build(chunk[0].clone())?, build(chunk[1].clone())?));
            }
            Ok(Expr::Dict(pairs))
        }

        // ---- unary / binary ----
        Rule::not_expr => {
            let parts = children(&pair);
            match parts.as_slice() {
                [op, operand] if op.as_rule() == Rule::not_op => {
                    Ok(Expr::Unary(UnaryOp::Not, Box::new(build(operand.clone())?)))
                }
                [operand] => build(operand.clone()),
                _ => Err(syntax_error(format!("malformed not-expression `{text}`"))),
            }
        }
        Rule::unary => {
            let parts = children(&pair);
            match parts.as_slice() {
                [op, operand] if op.as_rule() == Rule::unary_op => {
                    let op = if op.as_str().trim() == "-" {
                        UnaryOp::Neg
                    } else {
                        UnaryOp::Pos
                    };
                    Ok(Expr::Unary(op, Box::new(build(operand.clone())?)))
                }
                [operand] => build(operand.clone()),
                _ => Err(syntax_error(format!("malformed unary expression `{text}`"))),
            }
        }
        Rule::power => {
            let parts = children(&pair);
            match parts.as_slice() {
                [base] => build(base.clone()),
                [base, _, exponent] => Ok(Expr::Binary(
                    BinOp::Pow,
                    Box::new(build(base.clone())?),
                    Box::new(build(exponent.clone())?),
                )),
                _ => Err(syntax_error(format!("malformed power expression `{text}`"))),
            }
        }
        Rule::additive => fold_binary(&pair, &[("+", BinOp::Add), ("-", BinOp::Sub)]),
        Rule::multiplicative => fold_binary(
            &pair,
            &[("*", BinOp::Mult), ("/", BinOp::Div), ("%", BinOp::Mod)],
        ),

        // ---- boolean / comparison ----
        Rule::or_expr => fold_bool(&pair, BoolOp::Or),
        Rule::and_expr => fold_bool(&pair, BoolOp::And),
        Rule::comparison => {
            let parts = children(&pair);
            let mut ops = Vec::new();
            let mut comparators = Vec::new();
            for (i, part) in parts.iter().enumerate() {
                if i % 2 == 1 {
                    ops.push(match op_text(part).as_str() {
                        "==" => CmpOp::Eq,
                        "!=" => CmpOp::NotEq,
                        "<=" => CmpOp::LtE,
                        ">=" => CmpOp::GtE,
                        "<" => CmpOp::Lt,
                        ">" => CmpOp::Gt,
                        "is" => CmpOp::Is,
                        "isnot" => CmpOp::IsNot,
                        "in" => CmpOp::In,
                        "notin" | "not_in" => CmpOp::NotIn,
                        other => {
                            return Err(syntax_error(format!("unknown comparison operator `{other}`")))
                        }
                    });
                } else if i == 0 {
                    continue;
                } else {
                    comparators.push(build(part.clone())?);
                }
            }
            let left = parts
                .first()
                .ok_or_else(|| syntax_error(format!("malformed comparison `{text}`")))?;
            if comparators.len() != ops.len() {
                return Err(syntax_error(format!("malformed comparison `{text}`")));
            }
            let left = build(left.clone())?;
            // No operator at all: `comparison` matched a bare operand, which is
            // the operand itself (Python's `ast` has no one-sided `Compare`).
            if ops.is_empty() {
                return Ok(left);
            }
            Ok(Expr::Compare(Box::new(left), ops, comparators))
        }

        // ---- postfix chains ----
        Rule::postfix => {
            let parts = children(&pair);
            let mut base = parts
                .first()
                .ok_or_else(|| syntax_error(format!("malformed postfix `{text}`")))
                .and_then(|p| build(p.clone()))?;
            for part in parts.iter().skip(1) {
                base = match part.as_rule() {
                    Rule::subscript => Expr::Subscript(Box::new(base), build_sub(part)?),
                    Rule::attribute => Expr::Attribute(
                        Box::new(base),
                        child(part)?.as_str().to_string(),
                    ),
                    // `base(args)` — Python's `Call` with `func = <base>`,
                    // which is how a method call (base = an `Attribute`) and a
                    // call on a call's result are both reached.
                    Rule::call_suffix => Expr::Call(
                        Box::new(base),
                        children(part).into_iter().map(build).collect::<Result<_, _>>()?,
                    ),
                    _ => return Err(syntax_error(format!("malformed postfix `{text}`"))),
                };
            }
            Ok(base)
        }
        Rule::call => {
            // `name(args)` — the bare-name spelling of `call_suffix`, which is
            // its own child rule.
            let parts = children(&pair);
            let (func, rest) = parts
                .split_first()
                .ok_or_else(|| syntax_error(format!("malformed call `{text}`")))?;
            let suffix = rest
                .first()
                .ok_or_else(|| syntax_error(format!("malformed call `{text}`")))?;
            Ok(Expr::Call(
                Box::new(Expr::Name(func.as_str().to_string())),
                children(suffix).into_iter().map(build).collect::<Result<_, _>>()?,
            ))
        }

        other => Err(syntax_error(format!(
            "unexpected `{:?}` in expression `{text}`",
            other
        ))),
    }
}

fn fold_binary(pair: &Pair<'_, Rule>, ops: &[(&str, BinOp)]) -> Result<Expr, BaseError> {
    let parts = children(pair);
    if parts.len() % 2 == 0 {
        return Err(syntax_error(format!("malformed arithmetic `{}`", pair.as_str())));
    }
    let mut acc = build(parts[0].clone())?;
    for chunk in parts[1..].chunks(2) {
        let op = op_text(&chunk[0]);
        let op = ops
            .iter()
            .find(|(symbol, _)| *symbol == op)
            .map(|(_, op)| *op)
            .ok_or_else(|| syntax_error(format!("unknown arithmetic operator `{op}`")))?;
        acc = Expr::Binary(op, Box::new(acc), Box::new(build(chunk[1].clone())?));
    }
    Ok(acc)
}

fn fold_bool(pair: &Pair<'_, Rule>, op: BoolOp) -> Result<Expr, BaseError> {
    let parts = children(pair);
    let mut values = Vec::with_capacity(parts.len() / 2 + 1);
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 0 {
            values.push(build(part.clone())?);
        }
    }
    // `a and b` has two operands, but the rule also matches a lone operand
    // (`a`) — Python's AST has no `BoolOp` there, and wrapping it would fold the
    // value through truthiness, turning `len(x)` into `bool`.
    match values.len() {
        0 => Err(syntax_error(format!("empty boolean expression `{}`", pair.as_str()))),
        1 => Ok(values.remove(0)),
        _ => Ok(Expr::Bool(op, values)),
    }
}

fn build_sub(pair: &Pair<'_, Rule>) -> Result<Sub, BaseError> {
    let parts = children(pair);
    let mut lower = None;
    let mut upper = None;
    let mut step = None;
    let mut colons = 0usize;
    for part in &parts {
        if part.as_rule() == Rule::colon {
            colons += 1;
            continue;
        }
        let operand = Some(Box::new(build(part.clone())?));
        match colons {
            0 => lower = operand,
            1 => upper = operand,
            _ => step = operand,
        }
    }
    if colons == 0 {
        return match lower {
            Some(index) => Ok(Sub::Index(index)),
            None => Err(syntax_error(format!(
                "empty subscript `{}`",
                pair.as_str()
            ))),
        };
    }
    Ok(Sub::Slice { lower, upper, step })
}

/// A number literal: `_` separators are ignored, a `.`/exponent makes it a
/// float, and an integer that does not fit `i64` follows
/// [`super::python_values`]'s documented fallback.
fn parse_number(text: &str) -> Result<Value, BaseError> {
    let cleaned: String = text.chars().filter(|c| *c != '_').collect();
    if cleaned.contains('.') || cleaned.contains('e') || cleaned.contains('E') {
        return cleaned
            .parse::<f64>()
            .map(pv::json_f64)
            .map_err(|e| syntax_error(format!("invalid number literal `{text}`: {e}")));
    }
    if let Ok(i) = cleaned.parse::<i64>() {
        return Ok(Value::from(i));
    }
    if let Ok(u) = cleaned.parse::<u64>() {
        return Ok(Value::from(u));
    }
    cleaned
        .parse::<f64>()
        .map(pv::json_f64)
        .map_err(|e| syntax_error(format!("invalid number literal `{text}`: {e}")))
}

/// Python's string-literal escapes, minus the exotic ones
/// (`\N{...}`), for the two quote styles the grammar accepts.
fn unescape_string(text: &str) -> String {
    let inner = &text[1..text.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('a') => out.push('\u{7}'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('v') => out.push('\u{b}'),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(byte) => out.push(byte as char),
                    Err(_) => out.push_str("\\x"),
                }
            }
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => out.push_str("\\u"),
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

// ============================== depth checking =============================

/// `_check_ast_depth` (`expression.py:192-258`), including its quirk that a
/// plain (non-slice) subscript does not count its index expression.
fn check_depth(node: &Expr, depth: u32) -> Result<(), BaseError> {
    if depth > MAX_AST_DEPTH {
        return Err(eval_error(format!(
            "expression nesting depth exceeds maximum allowed depth of {MAX_AST_DEPTH}"
        )));
    }
    match node {
        Expr::Const(_) | Expr::VarRef(_) | Expr::Name(_) => Ok(()),
        Expr::Unary(_, operand) => check_depth(operand, depth + 1),
        Expr::Binary(_, left, right) => {
            check_depth(left, depth + 1)?;
            check_depth(right, depth + 1)
        }
        Expr::Bool(_, values) => {
            for value in values {
                check_depth(value, depth + 1)?;
            }
            Ok(())
        }
        Expr::Compare(left, _, comparators) => {
            check_depth(left, depth + 1)?;
            for comparator in comparators {
                check_depth(comparator, depth + 1)?;
            }
            Ok(())
        }
        Expr::List(items) | Expr::Tuple(items) => {
            for item in items {
                check_depth(item, depth + 1)?;
            }
            Ok(())
        }
        Expr::Dict(pairs) => {
            for (key, value) in pairs {
                check_depth(key, depth + 1)?;
                check_depth(value, depth + 1)?;
            }
            Ok(())
        }
        Expr::Subscript(value, sub) => {
            check_depth(value, depth + 1)?;
            match sub {
                Sub::Index(_) => Ok(()),
                Sub::Slice { lower, upper, step } => {
                    for bound in [lower, upper, step].into_iter().flatten() {
                        check_depth(bound, depth + 1)?;
                    }
                    Ok(())
                }
            }
        }
        Expr::Attribute(value, _) => check_depth(value, depth + 1),
        Expr::Call(func, args) => {
            check_depth(func, depth + 1)?;
            for arg in args {
                check_depth(arg, depth + 1)?;
            }
            Ok(())
        }
    }
}

// =============================== evaluation ================================

/// The runtime bindings `_evaluate_expression` assembles
/// (`expression.py:79-97`): the resolved `${path}` values and the `inputs`
/// object (keyed by the *full* match, exactly like Python's dict).
struct Env<'a> {
    vars: &'a HashMap<String, Value>,
    inputs: &'a Value,
}

/// The runtime callables (`expression.py:79-92` minus the operator aliases,
/// which the grammar can never reach as calls — see the module docs).
const RUNTIME_CALLABLES: &[&str] = &[
    "len",
    "length",
    "bool",
    "sum",
    "is_empty",
    "is_not_empty",
    "_safe_is_empty",
    "_safe_is_not_empty",
];

fn eval(node: &Expr, env: &Env<'_>) -> Result<Value, BaseError> {
    match node {
        Expr::Const(v) => Ok(v.clone()),
        Expr::VarRef(path) => Ok(env.vars.get(path).cloned().unwrap_or(Value::Null)),
        Expr::Name(name) => eval_name(name, env),
        Expr::Unary(op, operand) => {
            let value = eval(operand, env)?;
            match op {
                UnaryOp::Not => Ok(Value::Bool(!is_truthy(&value))),
                UnaryOp::Neg => pv::neg(&value).map_err(propagate),
                UnaryOp::Pos => pv::pos(&value).map_err(propagate),
            }
        }
        Expr::Binary(op, left, right) => {
            // Python evaluates left, then right, then applies
            // (`expression.py:325-326`).
            let a = eval(left, env)?;
            let b = eval(right, env)?;
            let outcome = match op {
                BinOp::Add => pv::add(&a, &b),
                BinOp::Sub => pv::sub(&a, &b),
                BinOp::Mult => pv::mul(&a, &b),
                BinOp::Div => pv::div(&a, &b),
                BinOp::Mod => pv::modulo(&a, &b),
                BinOp::Pow => pv::pow(&a, &b),
            };
            outcome.map_err(propagate)
        }
        Expr::Bool(op, values) => {
            // `all(values)` / `any(values)` over a fully evaluated list —
            // Python's `_evaluate_bool_op` has no short circuit
            // (`expression.py:380-383`).
            let mut results = Vec::with_capacity(values.len());
            for value in values {
                results.push(eval(value, env)?);
            }
            Ok(Value::Bool(match op {
                BoolOp::And => results.iter().all(is_truthy),
                BoolOp::Or => results.iter().any(is_truthy),
            }))
        }
        Expr::Compare(left, ops, comparators) => {
            let current = eval(left, env)?;
            for (op, comparator) in ops.iter().zip(comparators.iter()) {
                let other = eval(comparator, env)?;
                if !compare(&current, &other, *op)? {
                    return Ok(Value::Bool(false));
                }
                // `expression.py:386-392` never reassigns `left` — kept.
            }
            Ok(Value::Bool(true))
        }
        Expr::List(items) => {
            if items.len() > MAX_COLLECTION_SIZE as usize {
                return Err(eval_error(format!(
                    "list contains too many elements, maximum allowed is {MAX_COLLECTION_SIZE}"
                )));
            }
            items
                .iter()
                .map(|item| eval(item, env))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        Expr::Tuple(items) => items
            .iter()
            .map(|item| eval(item, env))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Expr::Dict(pairs) => {
            if pairs.len() > MAX_COLLECTION_SIZE as usize {
                return Err(eval_error(format!(
                    "dictionary contains too many key-value pairs, maximum allowed is {MAX_COLLECTION_SIZE}"
                )));
            }
            let mut map = Map::new();
            for (key, value) in pairs {
                let key = eval(key, env)?;
                let value = eval(value, env)?;
                map.insert(dict_key(&key), value);
            }
            Ok(Value::Object(map))
        }
        Expr::Subscript(value, sub) => {
            let container = eval(value, env)?;
            if let Some(len) = pv::length(&container) {
                if len > MAX_COLLECTION_SIZE as usize {
                    return Err(eval_error(format!(
                        "collection size exceeds maximum allowed size of {MAX_COLLECTION_SIZE}"
                    )));
                }
            }
            match sub {
                Sub::Index(index) => {
                    let index = eval(index, env)?;
                    index_value(&container, &index)
                }
                Sub::Slice { lower, upper, step } => {
                    let lower = eval_bound(lower, env)?;
                    let upper = eval_bound(upper, env)?;
                    let step = eval_bound(step, env)?;
                    // `expression.py:477-482`: only two explicit integer bounds
                    // can trip this guard.
                    if let (Some(lo), Some(hi)) = (lower.as_ref(), upper.as_ref()) {
                        if let (Some(lo), Some(hi)) = (pv::as_int_exact(lo), pv::as_int_exact(hi))
                        {
                            if hi - lo > MAX_COLLECTION_SIZE as i128 {
                                return Err(eval_error(format!(
                                    "slice operation would create collection exceeding maximum size of {MAX_COLLECTION_SIZE}"
                                )));
                            }
                        }
                    }
                    slice_value(&container, lower, upper, step)
                }
            }
        }
        Expr::Attribute(value, attr) => {
            let container = eval(value, env)?;
            // `expression.py:494-509`, in Python's order: the dunder check, the
            // sensitive-name list, then the lookup.
            if attr.starts_with("__") && attr.ends_with("__") {
                return Err(eval_error(format!(
                    "disallowed operation: access to special attribute '{attr}' is prohibited"
                )));
            }
            const SENSITIVE: &[&str] = &[
                "__class__",
                "__bases__",
                "__subclasses__",
                "__module__",
                "__dict__",
            ];
            if SENSITIVE.contains(&attr.as_str()) {
                return Err(eval_error(format!(
                    "disallowed operation: Access to sensitive attribute '{attr}' is prohibited"
                )));
            }
            match &container {
                Value::Object(map) => map.get(attr.as_str()).cloned().ok_or_else(|| {
                    // Python hardcodes `'dict'` in this message
                    // (`expression.py:521`).
                    eval_error(format!("'dict' object has no attribute '{attr}'"))
                }),
                _ => Err(eval_error(format!(
                    "'dict' object has no attribute '{attr}'"
                ))),
            }
        }
        Expr::Call(func, args) => eval_call(func, args, env),
    }
}

/// [`pv::PyFailure`] → the error `_evaluate_ast` would have raised.
fn propagate(failure: pv::PyFailure) -> BaseError {
    match failure {
        pv::PyFailure::Exception(msg) => ast_error(msg),
        pv::PyFailure::GuardError(msg) => eval_error(msg),
    }
}

fn eval_bound(
    bound: &Option<Box<Expr>>,
    env: &Env<'_>,
) -> Result<Option<Value>, BaseError> {
    match bound {
        None => Ok(None),
        Some(expr) => eval(expr, env).map(Some),
    }
}

/// `_evaluate_name` (`expression.py:428-457`), minus its `int()`/`float()`
/// fallbacks: the grammar's identifiers start with a letter or `_`, so a name
/// can never be a numeric literal.
fn eval_name(name: &str, env: &Env<'_>) -> Result<Value, BaseError> {
    if name == "inputs" {
        return Ok(env.inputs.clone());
    }
    if RUNTIME_CALLABLES.contains(&name) {
        return Err(eval_error(format!(
            "name '{name}' is not a value in an expression (runtime callables are only valid as calls)"
        )));
    }
    Err(eval_error(format!("name '{name}' is not defined")))
}

fn eval_call(func: &Expr, args: &[Expr], env: &Env<'_>) -> Result<Value, BaseError> {
    // Python evaluates `node.func` first, so an unknown callee reports the name
    // error before the callable check (`expression.py:527-533`).
    let name = match func {
        Expr::Name(name) => name.as_str(),
        other => {
            let value = eval(other, env)?;
            return Err(eval_error(format!(
                "function {value} is not defined or not callable"
            )));
        }
    };
    if !RUNTIME_CALLABLES.contains(&name) && name != "inputs" {
        return Err(eval_error(format!("name '{name}' is not defined")));
    }
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        values.push(eval(arg, env)?);
    }
    call_runtime(name, &values)
}

/// The runtime table's callables (`expression.py:79-92`).
fn call_runtime(name: &str, args: &[Value]) -> Result<Value, BaseError> {
    let arity = |expected: &str| -> BaseError {
        ast_error(format!(
            "{name}() takes {expected} argument ({} given)",
            args.len()
        ))
    };
    let single = |args: &[Value]| -> Result<Value, BaseError> {
        match args {
            [only] => Ok(only.clone()),
            _ => Err(arity("exactly one")),
        }
    };
    match name {
        "len" | "length" => pv::safe_len(&single(args)?)
            .map(|len| json!(len))
            .map_err(propagate),
        "is_empty" | "_safe_is_empty" => pv::safe_is_empty(&single(args)?)
            .map(Value::Bool)
            .map_err(propagate),
        "is_not_empty" | "_safe_is_not_empty" => pv::safe_is_not_empty(&single(args)?)
            .map(Value::Bool)
            .map_err(propagate),
        "bool" => Ok(Value::Bool(is_truthy(&single(args)?))),
        "sum" => {
            let (items, start) = match args {
                [items] => (items, json!(0)),
                [items, start] => (items, start.clone()),
                _ => return Err(arity("at most two")),
            };
            let Value::Array(items) = items else {
                return Err(ast_error(format!(
                    "'{}' object is not iterable",
                    pv::type_name(items)
                )));
            };
            let mut total = start;
            for item in items {
                total = pv::add(&total, item).map_err(propagate)?;
            }
            Ok(total)
        }
        other => Err(eval_error(format!("name '{other}' is not defined"))),
    }
}

/// Python's `is` / `is not`. JSON has no identity, so this compares the
/// scalar cases by value and everything else as distinct (module docs).
fn is_identical(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => false,
    }
}

/// `_compare_values` (`expression.py:395-425`).
fn compare(left: &Value, right: &Value, op: CmpOp) -> Result<bool, BaseError> {
    match op {
        CmpOp::Eq => Ok(pv::equal(left, right)),
        CmpOp::NotEq => Ok(!pv::equal(left, right)),
        CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE => {
            let order = pv::ordering(left, right).ok_or_else(|| {
                ast_error(format!(
                    "'{}' not supported between instances of '{}' and '{}'",
                    op.symbol(),
                    pv::type_name(left),
                    pv::type_name(right)
                ))
            })?;
            Ok(match op {
                CmpOp::Lt => order.is_lt(),
                CmpOp::LtE => order.is_le(),
                CmpOp::Gt => order.is_gt(),
                _ => order.is_ge(),
            })
        }
        CmpOp::Is => Ok(is_identical(left, right)),
        CmpOp::IsNot => Ok(!is_identical(left, right)),
        // `TypeError` swallowed into `False` (`expression.py:412-421`).
        CmpOp::In => Ok(pv::py_in(left, right).unwrap_or(false)),
        CmpOp::NotIn => Ok(!pv::py_in(left, right).unwrap_or(false)),
    }
}

/// A dict literal key as a JSON object key (module docs: strings pass through,
/// everything else is stringified).
fn dict_key(key: &Value) -> String {
    match key {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The index as an `i128`, or Python's `TypeError` for the container's kind.
fn require_int(container: &Value, index: &Value) -> Result<i128, BaseError> {
    pv::as_int_exact(index).ok_or_else(|| {
        ast_error(format!(
            "{} indices must be integers or slices, not {}",
            pv::type_name(container),
            pv::type_name(index)
        ))
    })
}

/// `value[index]` for the three container kinds Python's `__getitem__` covers:
/// sequences by integer index (negative indices wrap), JSON objects by key —
/// a string index is the key itself (`{"a": 1}["a"]`), anything else is
/// stringified (module docs).
fn index_value(container: &Value, index: &Value) -> Result<Value, BaseError> {
    match container {
        Value::Array(items) => {
            let index = require_int(container, index)?;
            pv::normalise_index(index, items.len())
                .and_then(|i| items.get(i).cloned())
                .ok_or_else(|| ast_error("list index out of range"))
        }
        Value::String(s) => {
            let index = require_int(container, index)?;
            let chars: Vec<char> = s.chars().collect();
            pv::normalise_index(index, chars.len())
                .and_then(|i| chars.get(i).copied())
                .map(|c| Value::String(c.to_string()))
                .ok_or_else(|| ast_error("string index out of range"))
        }
        Value::Object(map) => {
            let key = match index {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            map.get(&key)
                .cloned()
                .ok_or_else(|| ast_error(format!("'{key}'")))
        }
        other => Err(ast_error(format!(
            "'{}' object is not subscriptable",
            pv::type_name(other)
        ))),
    }
}

/// `value[lower:upper:step]` (`expression.py:470-485`).
fn slice_value(
    container: &Value,
    lower: Option<Value>,
    upper: Option<Value>,
    step: Option<Value>,
) -> Result<Value, BaseError> {
    let as_bound = |bound: &Option<Value>| -> Result<Option<i128>, BaseError> {
        match bound {
            None => Ok(None),
            Some(value) => match pv::as_int_exact(value) {
                Some(i) => Ok(Some(i)),
                None => Err(ast_error(format!(
                    "slice indices must be integers or None or have an __index__ method, not {}",
                    pv::type_name(value)
                ))),
            },
        }
    };
    let lower = as_bound(&lower)?;
    let upper = as_bound(&upper)?;
    let step = as_bound(&step)?;
    match container {
        Value::Array(items) => {
            let (start, stop, step) =
                pv::slice_bounds(items.len(), lower, upper, step).map_err(propagate)?;
            let mut out = Vec::new();
            let mut i = start;
            while (step > 0 && i < stop) || (step < 0 && i > stop) {
                match usize::try_from(i).ok().and_then(|idx| items.get(idx)) {
                    Some(item) => out.push(item.clone()),
                    None => break,
                }
                i += step;
            }
            Ok(Value::Array(out))
        }
        Value::String(s) => {
            let chars: Vec<char> = s.chars().collect();
            let (start, stop, step) =
                pv::slice_bounds(chars.len(), lower, upper, step).map_err(propagate)?;
            let mut out = String::new();
            let mut i = start;
            while (step > 0 && i < stop) || (step < 0 && i > stop) {
                match usize::try_from(i).ok().and_then(|idx| chars.get(idx)) {
                    Some(c) => out.push(*c),
                    None => break,
                }
                i += step;
            }
            Ok(Value::String(out))
        }
        other => Err(ast_error(format!(
            "'{}' object is not subscriptable",
            pv::type_name(other)
        ))),
    }
}

// ============================ the condition ================================

/// Python `ExpressionCondition` (`expression.py:29`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionCondition {
    expression: String,
    /// `self._matches`: every `${...}` in the raw expression, in source order
    /// and with duplicates — what `_get_inputs` walks (`expression.py:34`).
    matches: Vec<String>,
}

impl ExpressionCondition {
    /// `ExpressionCondition(expression)` — only the length guard runs here
    /// (`expression.py:35-40`); parsing happens per evaluation, like Python.
    pub fn new(expression: impl Into<String>) -> Result<Self, BaseError> {
        let expression = expression.into();
        if expression.chars().count() > MAX_EXPRESSION_LENGTH as usize {
            return Err(eval_error(format!(
                "expression length exceeds maximum allowed length of {MAX_EXPRESSION_LENGTH}"
            )));
        }
        let matches = find_var_refs(&expression);
        Ok(Self {
            expression,
            matches,
        })
    }

    /// `self._expression`.
    pub fn expression(&self) -> &str {
        &self.expression
    }

    /// `self._matches`.
    pub fn matches(&self) -> &[String] {
        &self.matches
    }

    /// `_get_inputs` (`expression.py:48-54`): the `${path}` → `get_global(path)`
    /// table, `{}` for an empty expression or no session.
    fn resolve_inputs(&self, session: Option<&dyn BaseSession>) -> Map<String, Value> {
        let Some(session) = session else {
            return Map::new();
        };
        if self.expression.is_empty() {
            return Map::new();
        }
        let mut inputs = Map::new();
        for full in &self.matches {
            let path = &full[2..full.len() - 1];
            let value = session
                .state()
                .get_global(&json!(path))
                .unwrap_or(Value::Null);
            inputs.insert(full.clone(), value);
        }
        inputs
    }

    /// `_evaluate_expression` (`expression.py:66-128`): resolve the variables,
    /// parse, check the depth, evaluate.
    fn evaluate(&self, session: &dyn BaseSession) -> Result<Value, BaseError> {
        self.evaluate_inputs(self.resolve_inputs(Some(session)))
    }

    /// 直接计算宿主提供的条件变量，无需创建工作流会话。
    ///
    /// 空表达式为真。变量优先取完整占位符键，再取去除占位符标记后的键；
    /// 缺失的变量按 null 处理。显式占位符键还可以通过 inputs 读取。
    ///
    /// # Errors
    /// 表达式无法解析、计算失败或超过求值上限时返回对应的表达式错误。
    pub fn evaluate_variables(&self, variables: &Map<String, Value>) -> Result<bool, BaseError> {
        if self.expression.is_empty() {
            return Ok(true);
        }
        let mut inputs = Map::new();
        for full in &self.matches {
            let path = &full[2..full.len() - 1];
            let value = variables.get(full).or_else(|| variables.get(path));
            inputs.insert(full.clone(), value.cloned().unwrap_or(Value::Null));
        }
        for (key, value) in variables {
            if key.starts_with("${") && key.ends_with('}') && !inputs.contains_key(key) {
                inputs.insert(key.clone(), value.clone());
            }
        }
        self.evaluate_inputs(inputs)
            .map(|result| is_truthy(&result))
    }

    fn evaluate_inputs(&self, inputs: Map<String, Value>) -> Result<Value, BaseError> {
        let mut vars: HashMap<String, Value> = HashMap::with_capacity(self.matches.len());
        for (full, value) in &inputs {
            let path = &full[2..full.len() - 1];
            vars.insert(path.to_string(), value.clone());
        }
        let tree = parse(&self.expression)?;
        check_depth(&tree, 1)?;
        eval(
            &tree,
            &Env {
                vars: &vars,
                inputs: &Value::Object(inputs),
            },
        )
    }
}

/// `re.findall(r"\$\{[^}]*\}", expression)` (`expression.py:33-34`).
fn find_var_refs(expression: &str) -> Vec<String> {
    let mut matches = Vec::new();
    let mut rest = expression;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            break;
        };
        matches.push(rest[start..start + 2 + end + 1].to_string());
        rest = &after[end + 1..];
    }
    matches
}

impl Condition for ExpressionCondition {
    fn invoke(
        &self,
        _inputs: &Value,
        session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        // `invoke` ignores its `inputs` argument and resolves its own
        // (`expression.py:56-59`); the caller applies Python truthiness.
        if self.expression.is_empty() {
            return Ok(CondResult::Bool(true));
        }
        Ok(CondResult::Bool(is_truthy(
            &self.evaluate(session.as_ref())?,
        )))
    }

    /// `ExpressionCondition.__call__` (`expression.py:61-64`) overrides
    /// `Condition.__call__`, so there is no `_atomic_invoke` — no
    /// `set_outputs` and **no `commit_cmp`**.
    fn call(&self, session: Arc<dyn BaseSession>) -> Result<bool, BaseError> {
        if self.expression.is_empty() {
            return Ok(true);
        }
        Ok(is_truthy(&self.evaluate(session.as_ref())?))
    }

    /// `trace_info` (`expression.py:42-46`).
    fn trace_info(&self, session: Option<&dyn BaseSession>) -> Value {
        json!({
            "bool_expression": self.expression,
            "inputs": Value::Object(self.resolve_inputs(session)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::components::condition::testing::{mock_session, RecordingState};

    /// Evaluate `expression` with the given `path → value` bindings — the Rust
    /// twin of `mock_state.get_global.side_effect`.
    fn evaluate_with(expression: &str, bindings: &[(&str, Value)]) -> Result<bool, BaseError> {
        let (session, state) = mock_session();
        for (path, value) in bindings {
            state.set_global(path, value.clone());
        }
        ExpressionCondition::new(expression)
            .expect("construct")
            .invoke(&json!({}), &session)
            .map(|result| result.value())
    }

    fn evaluate_err(expression: &str, bindings: &[(&str, Value)]) -> BaseError {
        evaluate_with(expression, bindings).expect_err("expected an error")
    }

    fn assert_message_contains(err: &BaseError, needle: &str) {
        assert!(
            err.message().contains(needle),
            "expected {needle:?} in {:?}",
            err.message()
        );
    }

    // ---- base behaviour (test_condition.py:205-324) ----

    #[test]
    fn preserves_boolean_substrings_in_variable_paths() {
        // test_condition.py:205 — the upstream `is_false_alarm` regression.
        let (session, state) = mock_session();
        state.set_global("node_llm.userFields.structured_output.is_false_alarm", json!(true));
        let cond = ExpressionCondition::new(
            "${node_llm.userFields.structured_output.is_false_alarm} == true",
        )
        .expect("construct");
        assert!(cond.invoke(&json!({}), &session).expect("invoke").value());
        assert_eq!(
            state.get_global_calls(),
            vec![json!("node_llm.userFields.structured_output.is_false_alarm")]
        );
    }

    #[test]
    fn initialization_keeps_the_expression_and_its_matches() {
        // test_condition.py:217.
        let cond = ExpressionCondition::new("${a} > 5 && ${b} < 10").expect("construct");
        assert_eq!(cond.expression(), "${a} > 5 && ${b} < 10");
        assert_eq!(cond.matches(), &["${a}".to_string(), "${b}".to_string()]);
    }

    #[test]
    fn invoke_with_true_and_false_results() {
        // test_condition.py:224 / :240.
        assert_eq!(
            evaluate_with("${a} > 5 && ${b} < 10", &[("a", json!(6)), ("b", json!(8))])
                .expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("${a} > 5 && ${b} < 10", &[("a", json!(4)), ("b", json!(8))])
                .expect("invoke"),
            false
        );
    }

    #[test]
    fn empty_expression_is_true() {
        // test_condition.py:256.
        let (session, state) = mock_session();
        let cond = ExpressionCondition::new("").expect("construct");
        assert!(cond.invoke(&json!({}), &session).expect("invoke").value());
        assert!(state.get_global_calls().is_empty());
        assert!(cond.call(session).expect("call"));
    }

    #[test]
    fn trace_info_carries_the_expression_and_resolved_inputs() {
        // test_condition.py:267.
        let (session, state) = mock_session();
        state.set_global("a", json!(6));
        state.set_global("b", json!(8));
        let cond = ExpressionCondition::new("${a} > 5 && ${b} < 10").expect("construct");
        let info = cond.trace_info(Some(session.as_ref()));
        assert_eq!(info["bool_expression"], json!("${a} > 5 && ${b} < 10"));
        assert_eq!(info["inputs"]["${a}"], json!(6));
        assert_eq!(info["inputs"]["${b}"], json!(8));
        // `_get_inputs(None)` is `{}` (`expression.py:49`).
        assert_eq!(
            ExpressionCondition::new("${a}").expect("construct").trace_info(None),
            json!({"bool_expression": "${a}", "inputs": {}})
        );
    }

    // ---- the dialect (test_condition.py:285-420) ----

    #[test]
    fn preprocessing_operators_and_keywords() {
        // test_condition.py:285 / :299 — rewritten by Python, parsed directly here.
        assert_eq!(
            evaluate_with(
                "${a} > 5 && ${b} < 10 || ${c} == 3",
                &[("a", json!(6)), ("b", json!(8)), ("c", json!(3))]
            )
            .expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("${a} > 0 && true", &[("a", json!(4))]).expect("invoke"),
            true
        );
    }

    #[test]
    fn preprocessing_functions() {
        // test_condition.py:312.
        assert_eq!(
            evaluate_with(
                "is_empty(${empty_list}) && is_not_empty(${non_empty_list})",
                &[("empty_list", json!([])), ("non_empty_list", json!([1, 2, 3]))]
            )
            .expect("invoke"),
            true
        );
    }

    #[test]
    fn arithmetic_operators() {
        // test_condition.py:326.
        assert_eq!(
            evaluate_with(
                "${a} + ${b} > 10 && ${c} * ${d} < 20",
                &[("a", json!(6)), ("b", json!(5)), ("c", json!(4)), ("d", json!(4))]
            )
            .expect("invoke"),
            true
        );
    }

    #[test]
    fn comparison_operators() {
        // test_condition.py:340.
        assert_eq!(
            evaluate_with(
                "${a} == ${b} && ${c} != ${d}",
                &[("a", json!(5)), ("b", json!(5)), ("c", json!(10)), ("d", json!(20))]
            )
            .expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with(
                "${a} in ${list} && ${b} not_in ${list}",
                &[("a", json!(1)), ("b", json!(4)), ("list", json!([1, 2, 3]))]
            )
            .expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with(
                "${a} is None && ${b} is not None",
                &[("a", json!(null)), ("b", json!("value"))]
            )
            .expect("invoke"),
            true
        );
    }

    #[test]
    fn boolean_operators() {
        // test_condition.py:367 — `and`/`or` in the dialect, not just `&&`/`||`.
        assert_eq!(
            evaluate_with(
                "(${a} > 5 and ${b} < 10) or ${c} == 3",
                &[("a", json!(4)), ("b", json!(8)), ("c", json!(3))]
            )
            .expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with(
                "not(${a} > 5) && ${b} != 3",
                &[("a", json!(4)), ("b", json!(2))]
            )
            .expect("invoke"),
            true
        );
    }

    #[test]
    fn unary_operators() {
        // test_condition.py:381 — `-(${a}) > 0 && not(${b} > 10)`.
        assert_eq!(
            evaluate_with(
                "-(${a}) > 0 && not(${b} > 10)",
                &[("a", json!(-5)), ("b", json!(5))]
            )
            .expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("+(${a}) > 0", &[("a", json!(5))]).expect("invoke"),
            true
        );
    }

    #[test]
    fn data_structures_and_function_calls() {
        // test_condition.py:395 / :408.
        assert_eq!(
            evaluate_with("${a} == 2", &[("a", json!(2))]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("len(${list}) == 3", &[("list", json!([1, 2, 3]))]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("[1, 2, 3] == [1, 2, 3]", &[]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("(1, 2)[1] == 2 && {\"a\": 1}[\"a\"] == 1", &[]).expect("invoke"),
            true
        );
    }

    #[test]
    fn complex_nested_expression() {
        // test_condition.py:469.
        assert_eq!(
            evaluate_with(
                "(((${a} > 5 and ${b} < 10) or (${c} == 3 and ${d} != 4)) and (len(${list}) > 0))",
                &[
                    ("a", json!(4)),
                    ("b", json!(8)),
                    ("c", json!(3)),
                    ("d", json!(5)),
                    ("list", json!([1, 2, 3])),
                ]
            )
            .expect("invoke"),
            true
        );
    }

    // ---- error paths (test_condition.py:422-554) ----

    #[test]
    fn syntax_error_is_reported_at_evaluation_time() {
        // test_condition.py:422 — construction succeeds, `invoke` raises.
        let (session, _state) = mock_session();
        let cond = ExpressionCondition::new("${a} > 5 &&").expect("construct");
        let err = cond.invoke(&json!({}), &session).expect_err("syntax error");
        assert_eq!(err.status(), StatusCode::ExpressionSyntaxError);
    }

    #[test]
    fn eval_error_wraps_the_raw_python_exception() {
        // test_condition.py:434 — `5 + 'string'`.
        let err = evaluate_err("${a} + 'string'", &[("a", json!(5))]);
        assert_message_contains(
            &err,
            "error evaluating AST: unsupported operand type(s) for +: 'int' and 'str'",
        );
        assert_message_contains(&err, "expression evaluation error");
    }

    #[test]
    fn disallowed_operations() {
        // test_condition.py:447.
        assert_message_contains(
            &evaluate_err("disallowed_var > 5", &[]),
            "name 'disallowed_var' is not defined",
        );
        let err = evaluate_err("${a}.disallowed_attr", &[("a", json!(5))]);
        assert_message_contains(&err, "'dict' object has no attribute 'disallowed_attr'");
        assert_message_contains(
            &evaluate_err("str(${a})", &[("a", json!(5))]),
            "name 'str' is not defined",
        );
    }

    #[test]
    fn security_mechanism_blocks_imports_files_and_nested_eval() {
        // test_condition.py:485.
        for expression in [
            "__import__('os').system('ls')",
            "import('os').system('ls')",
            "open('test.txt', 'r')",
            "eval('2 + 2')",
        ] {
            let err = evaluate_err(expression, &[]);
            assert_message_contains(&err, "is not defined");
        }
    }

    #[test]
    fn prevents_object_method_escape() {
        // test_condition.py:511.
        let err = evaluate_err("${obj}.__class__", &[("obj", json!({}))]);
        assert_message_contains(&err, "prohibited");

        let err = evaluate_err("${obj}.__class__.__subclasses__()", &[("obj", json!({}))]);
        assert_message_contains(&err, "prohibited");
    }

    #[test]
    fn prevents_special_method_access() {
        // test_condition.py:534.
        let err = evaluate_err("len.__module__", &[]);
        assert_message_contains(&err, "expression evaluation error");

        let err = evaluate_err("${obj}.__dict__", &[("obj", json!({}))]);
        assert_message_contains(&err, "expression evaluation error");
        assert_message_contains(&err, "prohibited");
    }

    // ---- guardrails (test_condition.py:556-631) ----

    #[test]
    fn prevents_resource_exhaustion() {
        // test_condition.py:556.
        assert_message_contains(
            &evaluate_err("[0] * 1000000000", &[]),
            "operation would create collection exceeding maximum size",
        );
        // A comprehension is outside the dialect — a syntax error here, where
        // Python's evaluator rejects the AST node (module docs; both are
        // `BaseError`s, the upstream test only checks the type).
        let err = evaluate_err("dict([(i, i) for i in range(1000000000)])", &[]);
        assert_eq!(err.status(), StatusCode::ExpressionSyntaxError);
        // `[0:2000]` over 100 elements is *not* an error on either side
        // (the Python test only checks that it does not blow up).
        assert_eq!(
            evaluate_with(
                "${large_list}[0:2000]",
                &[("large_list", Value::Array((0..100).map(Value::from).collect()))]
            )
            .expect("invoke"),
            true
        );
    }

    #[test]
    fn large_collection_protection() {
        // test_condition.py:592.
        assert_message_contains(
            &evaluate_err("is_not_empty([0] * (10 ** 10))", &[]),
            "operation would create collection exceeding maximum size",
        );
        let large: Vec<Value> = (0..100001).map(|_| json!(1)).collect();
        assert_message_contains(
            &evaluate_err("is_not_empty(${large_list})", &[("large_list", Value::Array(large))]),
            "collection size exceeds maximum allowed size",
        );
        assert_message_contains(
            &evaluate_err("2 ** 1000", &[]),
            "exponent too large in power operation",
        );
    }

    #[test]
    fn large_list_literal_protection() {
        // test_condition.py:614.
        let elements: Vec<String> = (1..=100).map(|i| i.to_string()).collect();
        let expression = format!("len([{}]) == 100", elements.join(", "));
        assert_eq!(evaluate_with(&expression, &[]).expect("invoke"), true);

        let large: Vec<Value> = (0..100001).map(|_| json!(0)).collect();
        assert_message_contains(
            &evaluate_err("${very_large_list} * 2", &[("very_large_list", Value::Array(large))]),
            "operation would create collection exceeding maximum size",
        );
    }

    #[test]
    fn expression_length_limit() {
        // test_condition.py:632 — rejected at construction.
        let too_long = "${a} > 0".repeat(MAX_EXPRESSION_LENGTH as usize / 8 + 1);
        let err = ExpressionCondition::new(too_long).expect_err("too long");
        assert_message_contains(&err, "length exceeds maximum allowed length");

        // The safe expression is *not* rejected for its length. Upstream the
        // assertion is the same one: the test only fails if the length message
        // comes back, and its unbound `${a}` (`None`) raises the ordinary
        // `None > 0` evaluation error on the way (`test_condition.py:644-649`).
        let safe = ExpressionCondition::new("${a} > 0").expect("construct");
        let (session, _state) = mock_session();
        let err = safe.invoke(&json!({}), &session).expect_err("None > 0");
        assert!(
            !err.message().contains("length exceeds maximum allowed length"),
            "was: {}",
            err.message()
        );

        // Bound, it evaluates normally.
        assert_eq!(
            evaluate_with("${a} > 0", &[("a", json!(1))]).expect("invoke"),
            true
        );
    }

    #[test]
    fn nesting_depth_limit() {
        // test_condition.py:656 / :671 — `MAX_AST_DEPTH + 5` nested comparisons.
        let mut expression = "${a}".to_string();
        for _ in 0..MAX_AST_DEPTH + 5 {
            expression = format!("({expression} > 0)");
        }
        let err = evaluate_err(&expression, &[("a", json!(1))]);
        assert_message_contains(&err, "nesting depth exceeds maximum allowed depth");

        // A normal nesting depth still evaluates (test_condition.py:674).
        assert_eq!(
            evaluate_with("(((${a} > 0) && (${b} < 100)))", &[("a", json!(5)), ("b", json!(50))])
                .expect("invoke"),
            true
        );
    }

    #[test]
    fn parenthesised_nesting_below_the_parse_guard_is_accepted() {
        // Pure parentheses are not AST nodes, so they do not add depth — but
        // they do add parser recursion, which MAX_PARSE_NESTING caps. 40 levels
        // is ~12 MiB of parser stack: nothing on the parse thread's 64 MiB
        // budget, fatal on a default 2 MiB one.
        let expression = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(evaluate_with(&expression, &[]).expect("invoke"), true);
    }

    #[test]
    fn pathological_nesting_is_rejected_before_parsing() {
        // 2500 nested groups fit in MAX_EXPRESSION_LENGTH but would exhaust the
        // PEG parser's stack.
        let expression = format!("{}1{}", "(".repeat(150), ")".repeat(150));
        let err = evaluate_err(&expression, &[]);
        assert_message_contains(&err, "nesting is too deep to parse");
    }

    #[test]
    fn chained_unary_operators_are_capped() {
        // A `!` chain recurses once per operator (`not_expr` → `not_expr`), so
        // the bracket count cannot see it. Just past MAX_AST_DEPTH the chain
        // still parses and trips the ordinary depth guard.
        let deep = format!("{}true", "!".repeat(MAX_AST_DEPTH as usize + 1));
        assert_message_contains(&evaluate_err(&deep, &[]), "nesting depth exceeds");

        // Past the parse cap the scan rejects it outright, before the parser
        // ever sees it.
        let too_many = format!("{}true", "!".repeat(MAX_PARSE_UNARY + 1));
        let err = evaluate_err(&too_many, &[]);
        assert_message_contains(&err, "too many unary operators");
    }

    #[test]
    fn a_flat_binary_chain_is_not_mistaken_for_recursion() {
        // `additive` is a `*` loop, so a `+` chain costs the parser no stack:
        // the scan must not count those `+`s as unary operators. What the token
        // before each `+` decides is exactly what the parser decides — it ends
        // an operand, so the `+` is binary.
        let short = format!("{}1", "1 + ".repeat(30));
        assert_eq!(evaluate_with(&short, &[]).expect("invoke"), true);

        // A 300-term chain is rejected all the same — but by the ordinary AST
        // depth guard, which is what Python's left-nested `BinOp` chain hits
        // too. The message is the assertion: "too many unary operators" here
        // would mean the scan counted binary `+`s as recursion.
        let long = format!("{}1", "1 + ".repeat(300));
        assert_message_contains(&evaluate_err(&long, &[]), "nesting depth exceeds");
    }

    // ---- string literals (test_condition.py:695-825) ----

    #[test]
    fn string_comparison_with_boolean_looking_literals() {
        // test_condition.py:695 / :722.
        assert_eq!(
            evaluate_with("${a} ==\"true\"", &[("a", json!("true"))]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("${a} ==\"true\"", &[("a", json!("false"))]).expect("invoke"),
            false
        );
        assert_eq!(
            evaluate_with("${a} ==\"false\"", &[("a", json!("false"))]).expect("invoke"),
            true
        );
    }

    #[test]
    fn string_literal_preservation_with_boolean_identifier() {
        // test_condition.py:749.
        assert_eq!(
            evaluate_with("${a} ==\"true\" && true", &[("a", json!("true"))]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("${a} ==\"false\" && true", &[("a", json!("false"))]).expect("invoke"),
            true
        );
    }

    #[test]
    fn single_quote_string_literal_preservation() {
        // test_condition.py:781.
        assert_eq!(
            evaluate_with("${a} =='true'", &[("a", json!("true"))]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("${a} =='false'", &[("a", json!("false"))]).expect("invoke"),
            true
        );
        assert_eq!(
            evaluate_with("${a} =='true'", &[("a", json!("false"))]).expect("invoke"),
            false
        );
        assert_eq!(
            evaluate_with("${a} =='true' && true", &[("a", json!("true"))]).expect("invoke"),
            true
        );
    }

    #[test]
    fn quoted_variable_lookalikes_stay_string_content() {
        // Divergence: Python's masking step corrupts a `${...}` inside a
        // string literal (`expression.py:76-77`); the parser keeps it literal.
        assert_eq!(
            evaluate_with(r#""${a}" == "${a}""#, &[]).expect("invoke"),
            true
        );
    }

    // ---- the trait surface ----

    #[test]
    fn call_bypasses_the_atomic_invoke_commit() {
        // `ExpressionCondition.__call__` overrides `Condition.__call__`, so
        // `commit_cmp` never runs (`expression.py:61-64`).
        let (session, state) = mock_session();
        state.set_global("a", json!(1));
        let cond = ExpressionCondition::new("${a} > 0").expect("construct");
        assert!(cond.call(session).expect("call"));
        assert_eq!(state.commit_cmp_calls(), 0);
    }

    #[test]
    fn no_input_schema_and_a_positional_trace_info_signature() {
        let cond = ExpressionCondition::new("${a}").expect("construct");
        assert_eq!(cond.input_schema(), None);
        // The default trait label is the empty string; this class overrides it.
        assert_ne!(cond.trace_info(None), json!(""));
    }

    #[test]
    fn every_variable_occurrence_is_resolved_in_source_order() {
        // `_get_inputs` walks `self._matches`, duplicates included
        // (`expression.py:52-53`).
        let (session, state) = mock_session();
        state.set_global("a", json!(1));
        ExpressionCondition::new("${a} == ${a}")
            .expect("construct")
            .invoke(&json!({}), &session)
            .expect("invoke");
        assert_eq!(state.get_global_calls(), vec![json!("a"), json!("a")]);
    }

    #[test]
    fn recording_state_reports_what_it_was_asked_for() {
        // Guards the double: the assertions above only mean something while
        // `RecordingState` records what it is asked for.
        let (session, state) = mock_session();
        state.set_global("x", json!(7));
        let cond = ExpressionCondition::new("${x}").expect("construct");
        assert_eq!(cond.invoke(&json!({}), &session).expect("invoke").value(), true);
        assert_eq!(state.get_global_calls(), vec![json!("x")]);
        let _ = RecordingState::new(); // the double stays instantiable
    }
}
