//! JSON-RPC method-table dispatch for the A2A server — **transport-layer sink**.
//!
//! **Naming:** no same-named file under Java gold `extensions/a2a`. Gold keeps
//! this capability inside the a2a-java-sdk (`JSONRPCHandler`), invoked via
//! `JsonRpcTransportWrapper`. This module is the rust sink of that SDK
//! dispatch (from `a2a_server_lf::jsonrpc`), lifted out of axum so Spring/JNI
//! can call it.
//!
//! Mirrors `a2a_server_lf::jsonrpc` but returns pure [`DispatchResult`] values
//! instead of `axum::response::Response`, so a non-axum host (JNI from Spring
//! MVC) can drive the same dispatch + `RequestHandler` + SSE stream-assembly.
//!
//! This is **not new capability** — it is the existing SDK dispatch (method
//! table → `RequestHandler` trait → `JsonRpcResponse` / SSE stream) lifted out
//! of axum so a Java `JsonRpcTransportWrapper.handleRequest` thin shell can
//! delegate to it. The method names are the legacy Google names
//! (`SendMessage` / `SendStreamingMessage` / `GetTask` / ...) — same as the
//! SDK's `a2a::methods` constants and the Java a2a-java-sdk, so wire
//! compatibility is preserved with no translation.
//!
//! Wire format returned to the host:
//! - [`DispatchResult::Unary`] → a single `JsonRpcResponse` JSON value (the
//!   host wraps it as the JSON-RPC response body).
//! - [`DispatchResult::Stream`] → a `BoxStream<Result<Value, A2AError>>` of
//!   `JsonRpcResponse` JSON values (one per SSE `data:` line — same shape the
//!   SDK's `sse_jsonrpc_stream` produces: `JsonRpcResponse::success(id,
//!   protojson(StreamResponse))` per event, or `::error` on failure).
//!
//! Errors at the dispatch layer (bad jsonrpc version, unknown method, parse
//! error) are returned as a `JsonRpcResponse::error` unary result, matching the
//! SDK's `error_response`.

use std::collections::HashMap;
use std::sync::Arc;

use a2a::methods;
use a2a::{
    A2AError,
    // request/response payload types (protojson) — same set the SDK dispatches on.
    AgentCard,
    CancelTaskRequest,
    DeleteTaskPushNotificationConfigRequest,
    GetExtendedAgentCardRequest,
    GetTaskPushNotificationConfigRequest,
    GetTaskRequest,
    JsonRpcId,
    JsonRpcRequest,
    JsonRpcResponse,
    ListTaskPushNotificationConfigsRequest,
    ListTaskPushNotificationConfigsResponse,
    ListTasksRequest,
    ListTasksResponse,
    SendMessageRequest,
    SendMessageResponse,
    SubscribeToTaskRequest,
    Task,
    TaskPushNotificationConfig,
};
use a2a_pb::protojson_conv::{self, ProtoJsonPayload};
use a2a_server::middleware::ServiceParams;
use a2a_server::RequestHandler;
use axum::http::HeaderMap;
use futures::stream::{BoxStream, StreamExt};

/// Result of dispatching one JSON-RPC request: either a single response
/// (unary methods) or a stream of responses (streaming methods).
///
/// Both variants carry already-serialized `JsonRpcResponse` payloads (as
/// `serde_json::Value`), so the host layer only needs to write them to the
/// wire — no further A2A-spec serialization required.
pub enum DispatchResult {
    /// A single JSON-RPC response (unary methods: `SendMessage`, `GetTask`,
    /// `CancelTask`, push-config CRUD, `ListTasks`, `GetExtendedAgentCard`,
    /// and all error paths).
    Unary(serde_json::Value),
    /// A stream of JSON-RPC responses (streaming methods: `SendStreamingMessage`,
    /// `SubscribeToTask`) — one `Value` per event, same shape as the SDK's
    /// `sse_jsonrpc_stream` output.
    Stream(BoxStream<'static, Result<serde_json::Value, A2AError>>),
}

/// Dispatch a raw JSON-RPC request body against a [`RequestHandler`].
///
/// `body` is the JSON-RPC envelope (`{"jsonrpc":"2.0","method":"SendMessage",
/// "id":..,"params":..}`). `headers` feed [`extract_service_params`] (same as
/// the SDK axum handler) so the `RequestHandler` sees the same auth/trace
/// context. `handler` is typically an `Arc<DefaultRequestHandler<...>>`.
///
/// Parse failures / bad envelope / unknown method → [`DispatchResult::Unary`]
/// with a `JsonRpcResponse::error` payload (mirrors `error_response`).
/// Streaming methods → [`DispatchResult::Stream`].
pub async fn handle_jsonrpc_request<H>(
    body: &str,
    headers: &HeaderMap,
    handler: Arc<H>,
) -> DispatchResult
where
    H: RequestHandler,
{
    // Parse the JSON-RPC envelope. The SDK uses axum's `Json<JsonRpcRequest>`
    // extractor; we parse manually so we control the error shape.
    let request: JsonRpcRequest = match serde_json::from_str(body) {
        Ok(r) => r,
        Err(e) => {
            // SDK uses `parse_error` for invalid-JSON / struct-shape failures.
            return DispatchResult::Unary(error_value(JsonRpcId::Null, parse_error(&e)));
        }
    };

    let id = request.id.clone();
    if request.jsonrpc != "2.0" {
        return DispatchResult::Unary(error_value(
            id,
            A2AError::invalid_request("invalid jsonrpc version"),
        ));
    }

    let params = extract_service_params(headers);
    if methods::is_streaming(request.method.as_str()) {
        handle_streaming_request(&params, &request, &handler).await
    } else {
        DispatchResult::Unary(handle_unary_request(&params, &request, &handler).await)
    }
}

/// Mirror of `a2a_server_lf::jsonrpc::handle_unary_request` — returns a single
/// `JsonRpcResponse` JSON value (success or error).
async fn handle_unary_request<H>(
    params: &ServiceParams,
    request: &JsonRpcRequest,
    handler: &Arc<H>,
) -> serde_json::Value
where
    H: RequestHandler,
{
    let id = request.id.clone();
    let raw_params = request.params.clone().unwrap_or(serde_json::Value::Null);

    let result: Result<serde_json::Value, A2AError> = match request.method.as_str() {
        methods::SEND_MESSAGE => match protojson_conv::from_value::<SendMessageRequest>(raw_params)
        {
            Ok(req) => handler
                .send_message(params, req)
                .await
                .and_then(|r| protojson_value(&r)),
            Err(e) => Err(parse_error(e)),
        },
        methods::GET_TASK => match protojson_conv::from_value::<GetTaskRequest>(raw_params) {
            Ok(req) => handler
                .get_task(params, req)
                .await
                .and_then(|r| protojson_value(&r)),
            Err(e) => Err(parse_error(e)),
        },
        methods::LIST_TASKS => match protojson_conv::from_value::<ListTasksRequest>(raw_params) {
            Ok(req) => handler
                .list_tasks(params, req)
                .await
                .and_then(|r| protojson_value(&r)),
            Err(e) => Err(parse_error(e)),
        },
        methods::CANCEL_TASK => match protojson_conv::from_value::<CancelTaskRequest>(raw_params) {
            Ok(req) => handler
                .cancel_task(params, req)
                .await
                .and_then(|r| protojson_value(&r)),
            Err(e) => Err(parse_error(e)),
        },
        methods::CREATE_PUSH_CONFIG => match parse_create_push_config_request(raw_params) {
            Ok(req) => handler
                .create_push_config(params, req)
                .await
                .and_then(|r| protojson_value(&r)),
            Err(e) => Err(parse_error(e)),
        },
        methods::GET_PUSH_CONFIG => {
            match protojson_conv::from_value::<GetTaskPushNotificationConfigRequest>(raw_params) {
                Ok(req) => handler
                    .get_push_config(params, req)
                    .await
                    .and_then(|r| protojson_value(&r)),
                Err(e) => Err(parse_error(e)),
            }
        }
        methods::LIST_PUSH_CONFIGS => {
            match protojson_conv::from_value::<ListTaskPushNotificationConfigsRequest>(raw_params) {
                Ok(req) => handler
                    .list_push_configs(params, req)
                    .await
                    .and_then(|r| protojson_value(&r)),
                Err(e) => Err(parse_error(e)),
            }
        }
        methods::DELETE_PUSH_CONFIG => {
            match protojson_conv::from_value::<DeleteTaskPushNotificationConfigRequest>(raw_params)
            {
                Ok(req) => handler
                    .delete_push_config(params, req)
                    .await
                    .map(|_| serde_json::Value::Null),
                Err(e) => Err(parse_error(e)),
            }
        }
        methods::GET_EXTENDED_AGENT_CARD => {
            match protojson_conv::from_value::<GetExtendedAgentCardRequest>(raw_params) {
                Ok(req) => handler
                    .get_extended_agent_card(params, req)
                    .await
                    .and_then(|r| protojson_value(&r)),
                Err(e) => Err(parse_error(e)),
            }
        }
        "" => Err(A2AError::invalid_request("method is required")),
        other => Err(A2AError::method_not_found(other)),
    };

    match result {
        Ok(value) => JsonRpcResponse::success(id, value).to_value(),
        Err(e) => error_value(id, e),
    }
}

/// Mirror of `a2a_server_lf::jsonrpc::handle_streaming_request` — returns a
/// stream of `JsonRpcResponse` JSON values.
async fn handle_streaming_request<H>(
    params: &ServiceParams,
    request: &JsonRpcRequest,
    handler: &Arc<H>,
) -> DispatchResult
where
    H: RequestHandler,
{
    let id = request.id.clone();
    let raw_params = request.params.clone().unwrap_or(serde_json::Value::Null);

    match request.method.as_str() {
        methods::SEND_STREAMING_MESSAGE => {
            match protojson_conv::from_value::<SendMessageRequest>(raw_params) {
                Ok(req) => match handler.send_streaming_message(params, req).await {
                    Ok(stream) => DispatchResult::Stream(protojson_stream(id, stream)),
                    Err(e) => DispatchResult::Unary(error_value(id, e)),
                },
                Err(e) => DispatchResult::Unary(error_value(id, parse_error(e))),
            }
        }
        methods::SUBSCRIBE_TO_TASK => {
            match protojson_conv::from_value::<SubscribeToTaskRequest>(raw_params) {
                Ok(req) => match handler.subscribe_to_task(params, req).await {
                    Ok(stream) => DispatchResult::Stream(protojson_stream(id, stream)),
                    Err(e) => DispatchResult::Unary(error_value(id, e)),
                },
                Err(e) => DispatchResult::Unary(error_value(id, parse_error(e))),
            }
        }
        other => DispatchResult::Unary(error_value(id, A2AError::method_not_found(other))),
    }
}

// ---------------------------------------------------------------------------
// Serialization helpers — mirror `a2a_server_lf::jsonrpc` private fns.
// ---------------------------------------------------------------------------

/// Serialize a `ProtoJsonPayload` to a `serde_json::Value` (mirrors the SDK's
/// `protojson_value`). Used for every unary success path so the wire format
/// matches the SDK exactly.
fn protojson_value<T: ProtoJsonPayload>(value: &T) -> Result<serde_json::Value, A2AError> {
    protojson_conv::to_value(value)
        .map_err(|e| A2AError::internal(format!("failed to serialize ProtoJSON payload: {e}")))
}

/// Convert a stream of `StreamResponse`s into a stream of `JsonRpcResponse`
/// JSON values (mirrors the SDK's `protojson_stream` + `sse_jsonrpc_stream`
/// composition, minus the SSE `Event` wrapping which the host does).
fn protojson_stream(
    request_id: JsonRpcId,
    stream: BoxStream<'static, Result<a2a::StreamResponse, A2AError>>,
) -> BoxStream<'static, Result<serde_json::Value, A2AError>> {
    Box::pin(stream.map(move |item| match item {
        Ok(value) => match protojson_conv::to_value(&value) {
            Ok(result_val) => {
                Ok(JsonRpcResponse::success(request_id.clone(), result_val).to_value())
            }
            Err(e) => Err(A2AError::internal(format!(
                "failed to serialize ProtoJSON stream payload: {e}"
            ))),
        },
        Err(e) => Ok(JsonRpcResponse::error(request_id.clone(), e.to_jsonrpc_error()).to_value()),
    }))
}

/// Parse a `CreateTaskPushNotificationConfig` request. The SDK's
/// `parse_create_push_config_request` parses the params directly into a
/// `TaskPushNotificationConfig`.
fn parse_create_push_config_request(
    raw_params: serde_json::Value,
) -> Result<TaskPushNotificationConfig, String> {
    protojson_conv::from_value::<TaskPushNotificationConfig>(raw_params).map_err(|e| e.to_string())
}

/// Build a `JsonRpcResponse::error` and serialize it to a JSON value (mirrors
/// the SDK's `error_response`).
fn error_value(id: JsonRpcId, err: A2AError) -> serde_json::Value {
    JsonRpcResponse::error(id, err.to_jsonrpc_error()).to_value()
}

/// Mirror of the SDK's `parse_error` — an `invalid_params`-coded `A2AError`
/// for param/protojson parse failures.
fn parse_error(e: impl std::fmt::Display) -> A2AError {
    A2AError::invalid_params(format!("invalid params: {e}"))
}

/// Mirror of `a2a_server_lf::middleware::extract_service_params` (which is
/// `pub(crate)` and thus unreachable from outside the crate). Builds the same
/// header→multimap `ServiceParams` the SDK axum handler feeds its
/// `RequestHandler`, so auth/trace headers surface identically here.
pub fn extract_service_params(headers: &HeaderMap) -> ServiceParams {
    let mut params = ServiceParams::new();
    for (name, value) in headers {
        if let Ok(v) = value.to_str() {
            params
                .entry(name.as_str().to_owned())
                .or_default()
                .push(v.to_owned());
        }
    }
    params
}

// ---------------------------------------------------------------------------
// Trait extension: serialize a `JsonRpcResponse` to a `serde_json::Value`.
// `JsonRpcResponse` derives `Serialize`, so this is a one-liner, but kept as a
// named helper so every dispatch path uses the same serialization (and the
// `Stream` variant's per-event shape matches `sse_jsonrpc_stream`).
// ---------------------------------------------------------------------------

trait JsonRpcResponseExt {
    fn to_value(&self) -> serde_json::Value;
}

impl JsonRpcResponseExt for JsonRpcResponse {
    fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| serde_json::Value::Null)
    }
}

// Suppress unused-import warnings for types that are only named in the public
// dispatch surface (re-exports below pull their names into docs); the SDK's
// `RequestHandler` signatures reference them but our dispatch only forwards.
#[allow(unused_imports)]
use a2a::StreamResponse;

// Re-export the wire types the JNI bridge (and Java thin shell) need, so the
// jni crate doesn't depend on a2a-lf / a2a-server-lf directly — mirrors the
// existing `server` module re-export pattern.
pub use a2a_server::{DefaultRequestHandler, InMemoryTaskStore};

// Dummy uses to keep the named request/response types in the import surface
// (they document the dispatch table; the match arms consume the request
// types, the response types are the `RequestHandler` return values named in
// `.and_then` closures). `AgentCard`/`Task`/`SendMessageResponse`/... are
// referenced by the trait signatures above.
#[allow(dead_code)]
fn _types_named_in_signature(
    _: AgentCard,
    _: Task,
    _: SendMessageResponse,
    _: ListTasksResponse,
    _: ListTaskPushNotificationConfigsResponse,
) {
}

#[cfg(test)]
mod tests {
    use super::*;
    use a2a::methods;
    use a2a_server::DefaultRequestHandler;
    use axum::http::HeaderMap;

    /// A no-op executor + InMemoryTaskStore behind DefaultRequestHandler gives a
    /// real `RequestHandler` to dispatch against, exercising the parse + dispatch
    /// + serialize path without spinning up axum.
    struct NoopExecutor;

    impl a2a_server::AgentExecutor for NoopExecutor {
        fn execute(
            &self,
            ctx: a2a_server::ExecutorContext,
        ) -> futures::stream::BoxStream<'static, Result<StreamResponse, a2a::A2AError>> {
            use a2a::{Task, TaskState, TaskStatus};
            use futures::stream;
            let task = Task {
                id: ctx.task_id,
                context_id: ctx.context_id,
                status: TaskStatus {
                    state: TaskState::Completed,
                    message: None,
                    timestamp: None,
                },
                artifacts: None,
                history: None,
                metadata: None,
            };
            Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
        }

        fn cancel(
            &self,
            ctx: a2a_server::ExecutorContext,
        ) -> futures::stream::BoxStream<'static, Result<StreamResponse, a2a::A2AError>> {
            use a2a::{Task, TaskState, TaskStatus};
            use futures::stream;
            let task = Task {
                id: ctx.task_id,
                context_id: ctx.context_id,
                status: TaskStatus {
                    state: TaskState::Canceled,
                    message: None,
                    timestamp: None,
                },
                artifacts: None,
                history: None,
                metadata: None,
            };
            Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
        }
    }

    fn handler() -> Arc<DefaultRequestHandler> {
        Arc::new(DefaultRequestHandler::new(
            NoopExecutor,
            InMemoryTaskStore::default(),
        ))
    }

    #[tokio::test]
    async fn invalid_json_returns_parse_error_unary() {
        let h = handler();
        let res = handle_jsonrpc_request("not json", &HeaderMap::new(), h).await;
        match res {
            DispatchResult::Unary(v) => {
                assert!(v.get("error").is_some(), "expected error: {v}");
                assert!(v["error"]["code"].as_i64().is_some());
            }
            _ => panic!("expected Unary for invalid json"),
        }
    }

    #[tokio::test]
    async fn bad_jsonrpc_version_returns_invalid_request() {
        let h = handler();
        let body = r#"{"jsonrpc":"1.0","method":"GetTask","id":1}"#;
        let res = handle_jsonrpc_request(body, &HeaderMap::new(), h).await;
        match res {
            DispatchResult::Unary(v) => {
                assert!(v.get("error").is_some(), "expected error: {v}");
            }
            _ => panic!("expected Unary"),
        }
    }

    #[tokio::test]
    async fn unknown_method_returns_method_not_found() {
        let h = handler();
        let body = r#"{"jsonrpc":"2.0","method":"NoSuchMethod","id":7,"params":{}}"#;
        let res = handle_jsonrpc_request(body, &HeaderMap::new(), h).await;
        match res {
            DispatchResult::Unary(v) => {
                assert!(v.get("error").is_some(), "expected error: {v}");
                assert_eq!(v["id"], 7);
            }
            _ => panic!("expected Unary"),
        }
    }

    #[tokio::test]
    async fn send_streaming_returns_stream() {
        let h = handler();
        // SendStreamingMessage with a valid SendMessageRequest (protojson
        // camelCase; `messageId` is the one required Message field). The noop
        // executor yields one Task(Completed).
        let body = r#"{"jsonrpc":"2.0","method":"SendStreamingMessage","id":"s1","params":{"message":{"messageId":"m1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{}}}"#;
        let res = handle_jsonrpc_request(body, &HeaderMap::new(), h).await;
        match res {
            DispatchResult::Stream(mut s) => {
                let first = s.next().await;
                let v = first.expect("stream produced an event").expect("event ok");
                assert_eq!(v["jsonrpc"], "2.0");
                assert_eq!(v["id"], "s1");
                assert!(v.get("result").is_some(), "result present: {v}");
            }
            DispatchResult::Unary(v) => {
                panic!("expected Stream for SendStreamingMessage, got Unary: {v}");
            }
        }
    }

    #[tokio::test]
    async fn send_message_unary_returns_response() {
        let h = handler();
        let body = r#"{"jsonrpc":"2.0","method":"SendMessage","id":42,"params":{"message":{"messageId":"m1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{}}}"#;
        let res = handle_jsonrpc_request(body, &HeaderMap::new(), h).await;
        match res {
            DispatchResult::Unary(v) => {
                assert_eq!(v["jsonrpc"], "2.0");
                assert_eq!(v["id"], 42);
                assert!(
                    v.get("result").is_some(),
                    "SendMessage should succeed, got error: {v}"
                );
            }
            _ => panic!("expected Unary for SendMessage"),
        }
    }

    /// Method-name table sanity: the SDK uses Google legacy names, not v1
    /// spec names — so a `message/send` body must report method-not-found.
    #[tokio::test]
    async fn v1_spec_method_name_is_method_not_found() {
        let h = handler();
        let body = r#"{"jsonrpc":"2.0","method":"message/send","id":1,"params":{}}"#;
        let res = handle_jsonrpc_request(body, &HeaderMap::new(), h).await;
        match res {
            DispatchResult::Unary(v) => {
                assert!(v.get("error").is_some(), "v1 name should be rejected: {v}");
            }
            _ => panic!("expected Unary"),
        }
    }

    /// `methods::is_streaming` table matches the SDK.
    #[test]
    fn streaming_method_table() {
        assert!(methods::is_streaming(methods::SEND_STREAMING_MESSAGE));
        assert!(methods::is_streaming(methods::SUBSCRIBE_TO_TASK));
        assert!(!methods::is_streaming(methods::SEND_MESSAGE));
        assert!(!methods::is_streaming(methods::GET_TASK));
    }

    /// Smoke: `ServiceParams` type alias is `HashMap<String, Vec<String>>` —
    /// the same shape `extract_service_params` produces, so the dispatch
    /// surfaces headers to the handler exactly like the SDK axum path.
    #[test]
    fn service_params_is_header_multimap() {
        let _: ServiceParams = HashMap::new();
        let mut h = HeaderMap::new();
        h.insert("x-trace", "abc".parse().unwrap());
        let p = extract_service_params(&h);
        assert_eq!(
            p.get("x-trace").map(|v| v.as_slice()),
            Some(vec!["abc".to_string()].as_slice())
        );
    }
}
