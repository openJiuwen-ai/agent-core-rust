//! Legacy operator sub-package (Java `com.openjiuwen.core.operator.legacy`).
//!
//! The legacy `LLMCall` is the pre-`Operator`-framework LLM-call wrapper. It is
//! functionally superseded by [`crate::operator::llm_call::LLMCallOperator`]
//! but the java `dev_tools/tune/*` layer (Trainer / optimizers / ChatAgent — 9
//! files) still depends on it, so it is sunk here for the eventual tune port.

pub mod llm_call;

pub use llm_call::LLMCall;
