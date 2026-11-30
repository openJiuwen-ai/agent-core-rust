//! LLM-call sub-package (Java `com.openjiuwen.core.operator.llm_call`).
//!
//! - [`LLMCallOperator`] — the canonical LLM invocation operator with prompt
//!   tunables.
//! - [`LLMCall`] — backward-compatible alias of `LLMCallOperator` (Java
//!   `LLMCall extends LLMCallOperator`, zero added logic → Rust `pub type`).

pub mod llm_call;
pub mod llm_call_operator;

pub use llm_call_operator::LLMCallOperator;

// Java `LLMCall extends LLMCallOperator` is a 0-logic subclass (two ctors that
// delegate to super, no overridden methods). Rust expresses this as a type
// alias — preserving the public name consumers (java dev_tools/tune) expect.
pub use llm_call_operator::LLMCallOperator as LLMCall;
