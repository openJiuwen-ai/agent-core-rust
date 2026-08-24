//! Helpers for distributed MQ response construction.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.server_adapter.MqMessageUtils`.
//! Pure static helpers that build [`DmqResponseMessage`]s from a request +
//! a payload / error. Rust mirrors java's static-method shape as free
//! functions (no `MqMessageUtils` struct — the java class is a namespace,
//! not a stateful object).

use serde_json::Value;

use crate::common::exception::BaseError;
use crate::runner::drunner::dmessage_queue::message::{
    DMessageType, DmqRequestMessage, DmqResponseMessage, ResultType,
};

/// Build a streaming response chunk (mirrors java `buildStreamResponse`).
/// `seq` is the chunk sequence number; `last` marks the final chunk.
pub fn build_stream_response(
    request: &DmqRequestMessage,
    sender_id: &str,
    payload: Value,
    seq: i32,
    last: bool,
) -> DmqResponseMessage {
    let mut response = DmqResponseMessage::new();
    response.r#type = DMessageType::Output;
    response.set_message_id(request.message_id());
    response.set_body(payload);
    response.sender_id = sender_id.to_string();
    response.receiver_id = request.sender_id.clone();
    response.request_id = request.request_id.clone();
    response.seq = seq;
    response.last_chunk = last;
    response
}

/// Build the final (empty-body, last-chunk) response (mirrors java
/// `buildFinalResponse`). Sent after the last stream chunk to signal end.
pub fn build_final_response(
    request: &DmqRequestMessage,
    sender_id: &str,
    seq: i32,
) -> DmqResponseMessage {
    build_stream_response(
        request,
        sender_id,
        Value::Object(serde_json::Map::new()),
        seq,
        true,
    )
}

/// Build a single non-streaming result response (mirrors java
/// `buildBatchResponse`). `result_type` is set to `Message`.
pub fn build_batch_response(
    request: &DmqRequestMessage,
    sender_id: &str,
    result: Value,
) -> DmqResponseMessage {
    let mut response = build_stream_response(request, sender_id, result, 0, true);
    response.result_type = ResultType::Message;
    response
}

/// Build an error response (mirrors java `buildErrorResponse`). Sets
/// `result_type = Error`, `error_code` from the [`BaseError`] (or `-1` for
/// non-`BaseError` failures), and `error_msg` from the error's message.
pub fn build_error_response(
    request: &DmqRequestMessage,
    sender_id: &str,
    error: &BaseError,
) -> DmqResponseMessage {
    let mut response = build_stream_response(
        request,
        sender_id,
        Value::Object(serde_json::Map::new()),
        0,
        true,
    );
    response.result_type = ResultType::Error;
    response.set_error_code(error.code());
    response.set_error_msg(error.message());
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};
    use serde_json::json;

    fn req(message_id: &str, sender_id: &str, request_id: Option<&str>) -> DmqRequestMessage {
        let mut r = DmqRequestMessage::new();
        r.set_message_id(message_id);
        r.sender_id = sender_id.to_string();
        if let Some(rid) = request_id {
            r.request_id = rid.to_string();
        }
        r
    }

    #[test]
    fn build_stream_response_sets_fields() {
        let r = req("m1", "client", Some("rid"));
        let resp = build_stream_response(&r, "agent-1", json!({"chunk": 1}), 3, false);
        assert_eq!(resp.r#type, DMessageType::Output);
        assert_eq!(resp.message_id(), "m1");
        assert_eq!(resp.body(), Some(&json!({"chunk": 1})));
        assert_eq!(resp.sender_id, "agent-1");
        assert_eq!(resp.receiver_id, "client");
        assert_eq!(resp.request_id, "rid");
        assert_eq!(resp.seq, 3);
        assert!(!resp.is_last_chunk());
    }

    #[test]
    fn build_final_response_is_empty_and_last() {
        let r = req("m2", "client", None);
        let resp = build_final_response(&r, "agent-2", 5);
        assert_eq!(resp.body(), Some(&Value::Object(serde_json::Map::new())));
        assert!(resp.is_last_chunk());
        assert_eq!(resp.seq, 5);
    }

    #[test]
    fn build_batch_response_sets_message_type() {
        let r = req("m3", "client", None);
        let resp = build_batch_response(&r, "agent-3", json!({"answer": 42}));
        assert_eq!(resp.result_type, ResultType::Message);
        assert_eq!(resp.body(), Some(&json!({"answer": 42})));
        assert!(resp.is_last_chunk());
    }

    #[test]
    fn build_error_response_carries_code_and_msg() {
        let r = req("m4", "client", None);
        let err = build_error(StatusCode::MessageQueueMessageProcessExecutionError, "boom");
        let resp = build_error_response(&r, "agent-4", &err);
        assert_eq!(resp.result_type, ResultType::Error);
        assert_eq!(resp.error_code(), err.code());
        assert_eq!(resp.error_msg(), "boom");
        assert!(resp.is_last_chunk());
    }
}
