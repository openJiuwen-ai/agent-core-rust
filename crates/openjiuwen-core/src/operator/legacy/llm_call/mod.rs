//! Legacy `LLMCall` + `LegacyOptimizerCallback` (Java
//! `com.openjiuwen.core.operator.legacy.llm_call`).
//!
//! Sunk for the eventual `dev_tools/tune` port (9 java files hold an `LLMCall`
//! instance). This is the pre-`Operator`-framework wrapper; functionally
//! superseded by [`crate::operator::llm_call::LLMCallOperator`] but kept for
//! the tune-layer's coupling.

pub mod llm_call;

pub use llm_call::LLMCall;

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::session::SessionApi;

/// Callback for the legacy `LLMCall` compatibility path (Java
/// `com.openjiuwen.core.operator.legacy.llm_call.LegacyOptimizerCallback`,
/// `@FunctionalInterface`).
///
/// Java `void onComplete(String, Map, Object, Session) throws Exception` → Rust
/// `async fn on_complete(llm_call_id, inputs, response, session)`. The response
/// is an opaque `Value` (java `Object`) since the legacy path passes either the
/// `AssistantMessage` (sync) or the accumulated `String` (stream).
#[async_trait]
pub trait LegacyOptimizerCallback: Send + Sync {
    async fn on_complete(
        &self,
        llm_call_id: &str,
        inputs: &HashMap<String, Value>,
        response: Value,
        session: &dyn SessionApi,
    ) -> Result<(), BaseError>;
}
