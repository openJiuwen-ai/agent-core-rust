//! Per-request context for A2A server execution — mirrors Java
//! `com.openjiuwen.extensions.a2a.server.A2aRequestContext`.
//!
//! Extracted from the executor driver chain: `execute` / `drive_agent` /
//! `drive_duplex_react_agent` used to thread `task_id` + `context_id` as bare
//! `&str` params and dropped the SDK executor context's `service_params`
//! (http headers) at the executor boundary. Java carries all four through
//! `A2aRequestContext` into `A2aAgentHandler.invoke/stream`.

use std::collections::HashMap;

use a2a_server::ExecutorContext;
use serde_json::{Map, Value};

/// Per-request A2A server execution context — mirrors Java `A2aRequestContext`:
/// - `task_id`: A2A task id (`context.getTaskId()`)
/// - `session_id`: message `context_id` (`message.contextId()`), falling back
///   to the SDK executor `context_id` when no message is attached (cancel path)
/// - `metadata`: message metadata (empty map when absent)
/// - `http_headers`: flattened `service_params` — first header value per name,
///   mirroring the Java `Map<String, String>` header shape the JNI transport
///   feeds `JSONRPCContextKeys.HEADERS_KEY`
#[derive(Debug, Clone, Default, PartialEq)]
pub struct A2aRequestContext {
    task_id: String,
    session_id: String,
    metadata: Map<String, Value>,
    http_headers: HashMap<String, String>,
}

impl A2aRequestContext {
    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn metadata(&self) -> &Map<String, Value> {
        &self.metadata
    }

    pub fn http_headers(&self) -> &HashMap<String, String> {
        &self.http_headers
    }

    /// Build from the SDK executor context — mirrors Java
    /// `OpenJiuwenA2aAgentExecutor.buildRequestContext(message, context)`:
    /// taskId = `context.getTaskId()`, sessionId = `message.contextId()`,
    /// metadata = `message.metadata()` (empty when absent), httpHeaders =
    /// flattened `service_params` (first value wins).
    pub fn from_executor_context(ctx: &ExecutorContext) -> Self {
        let message = ctx.message.as_ref();
        Self {
            task_id: ctx.task_id.clone(),
            session_id: message
                .and_then(|m| m.context_id.clone())
                .unwrap_or_else(|| ctx.context_id.clone()),
            metadata: message
                .and_then(|m| m.metadata.clone())
                .map(|m| m.into_iter().collect())
                .unwrap_or_default(),
            http_headers: ctx
                .service_params
                .iter()
                .filter_map(|(name, values)| values.first().map(|v| (name.clone(), v.clone())))
                .collect(),
        }
    }

    pub fn builder() -> Builder {
        Builder::default()
    }
}

/// Mirrors Java `A2aRequestContext.Builder`.
#[derive(Debug, Default)]
pub struct Builder {
    task_id: String,
    session_id: String,
    metadata: Map<String, Value>,
    http_headers: HashMap<String, String>,
}

impl Builder {
    pub fn task_id(mut self, task_id: impl Into<String>) -> Self {
        self.task_id = task_id.into();
        self
    }

    pub fn session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = session_id.into();
        self
    }

    pub fn metadata(mut self, metadata: Map<String, Value>) -> Self {
        self.metadata = metadata;
        self
    }

    pub fn http_headers(mut self, http_headers: HashMap<String, String>) -> Self {
        self.http_headers = http_headers;
        self
    }

    pub fn build(self) -> A2aRequestContext {
        A2aRequestContext {
            task_id: self.task_id,
            session_id: self.session_id,
            metadata: self.metadata,
            http_headers: self.http_headers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use a2a::{Message, Part, Role};

    #[test]
    fn builder_roundtrip_and_empty_defaults() {
        let ctx = A2aRequestContext::builder()
            .task_id("t1")
            .session_id("c1")
            .build();
        assert_eq!(ctx.task_id(), "t1");
        assert_eq!(ctx.session_id(), "c1");
        assert!(ctx.metadata().is_empty());
        assert!(ctx.http_headers().is_empty());
    }

    #[test]
    fn from_executor_context_reads_message_ids_and_metadata() {
        let mut meta = HashMap::new();
        meta.insert("deviceId".to_string(), serde_json::json!("demo-device-001"));
        let mut message = Message::new(Role::User, vec![Part::text("hi")]);
        message.context_id = Some("ctx-9".to_string());
        message.metadata = Some(meta);
        let ctx = ExecutorContext {
            message: Some(message),
            task_id: "task-9".to_string(),
            stored_task: None,
            context_id: "ctx-fallback".to_string(),
            metadata: None,
            user: None,
            service_params: Default::default(),
            tenant: None,
        };

        let request_ctx = A2aRequestContext::from_executor_context(&ctx);
        assert_eq!(request_ctx.task_id(), "task-9");
        // Java sessionId = message.contextId() — the message's context wins.
        assert_eq!(request_ctx.session_id(), "ctx-9");
        assert_eq!(
            request_ctx.metadata().get("deviceId").and_then(|v| v.as_str()),
            Some("demo-device-001")
        );
        assert!(request_ctx.http_headers().is_empty());
    }

    #[test]
    fn from_executor_context_without_message_falls_back_and_flattens_headers() {
        let mut service_params = HashMap::new();
        service_params.insert("Authorization".to_string(), vec!["Bearer x".to_string()]);
        service_params.insert("x-multi".to_string(), vec!["a".to_string(), "b".to_string()]);
        let ctx = ExecutorContext {
            message: None,
            task_id: "task-10".to_string(),
            stored_task: None,
            context_id: "ctx-fallback".to_string(),
            metadata: None,
            user: None,
            service_params,
            tenant: None,
        };

        let request_ctx = A2aRequestContext::from_executor_context(&ctx);
        // No message (cancel path) — session id falls back to the SDK context id.
        assert_eq!(request_ctx.session_id(), "ctx-fallback");
        assert!(request_ctx.metadata().is_empty());
        assert_eq!(
            request_ctx.http_headers().get("Authorization"),
            Some(&"Bearer x".to_string())
        );
        // Multi-value headers collapse to the first value (Java Map<String, String> shape).
        assert_eq!(
            request_ctx.http_headers().get("x-multi"),
            Some(&"a".to_string())
        );
    }
}
