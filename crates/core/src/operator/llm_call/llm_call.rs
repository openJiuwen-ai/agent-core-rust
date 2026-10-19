//! Backward-compatible alias of [`LLMCallOperator`].
//!
//! Ported from `com.openjiuwen.core.operator.llm_call.LLMCall` (Java
//! `extends LLMCallOperator`). The Java subclass adds zero logic — two ctors
//! that delegate straight to `super(...)` with no overridden methods — so the
//! Rust mirror is a plain `pub type` re-export (see [`crate::operator::llm_call`]
//! mod root, which re-exports `LLMCallOperator as LLMCall`).
//!
//! Java consumers (`dev_tools/tune/*`) hold an `LLMCall` instance and call
//! `invoke` / `stream` on it; under the alias those calls dispatch straight to
//! `LLMCallOperator`'s impl. No `instanceof LLMCall`-vs-`LLMCallOperator`
//! distinction exists in the java sources (verified by reading the tune
//! consumers), so a type alias is semantically equivalent.
//!
//! This module exists so the package layout mirrors java file-for-file; the
//! real logic lives in [`llm_call_operator`].

// (No code here — `LLMCall` is re-exported as `LLMCallOperator` from the
//  package root. This file is intentionally minimal.)
