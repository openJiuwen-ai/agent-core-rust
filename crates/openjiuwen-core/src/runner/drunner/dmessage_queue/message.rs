//! Distributed-runner message types.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.dmessage_queue.message`:
//! - [`DMessageType`] — INPUT / STOP / OUTPUT (java enum).
//! - [`ResultType`] — MESSAGE / ERROR (java enum).
//! - [`DmqMessage`] — the base message; in java this is a class hierarchy
//!   (`DmqMessage extends QueueMessage`; `DmqRequestMessage` /
//!   `DmqResponseMessage extends DmqMessage`), and the MQ handler dispatches
//!   via `instanceof`. Rust mirrors that with a single enum carrying a
//!   [`Request`](DmqMessage::Request) / [`Response`](DmqMessage::Response)
//!   variant + a shared [`DmqCommon`] payload (message_id / body / error_code
//!   / error_msg), which is the idiomatic dispatch shape and serializes to
//!   the same wire format the java `MessageSerializer` produces.
//!
//! Java's `DmqMessage` overrides `getPayload()` to return `this` (so the
//! in-memory MQ handler sees the whole message, not just the business body).
//! Here the MQ carries a [`DmqMessage`] directly (no separate payload
//! indirection), so that override is unnecessary.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Distributed message type. Mirrors java `DMessageType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DMessageType {
    Input,
    Stop,
    Output,
}

impl DMessageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            DMessageType::Input => "INPUT",
            DMessageType::Stop => "STOP",
            DMessageType::Output => "OUTPUT",
        }
    }

    /// Lenient parse (java `DMessageType.valueOf` is case-sensitive; the wire
    /// format uses upper-case, but be tolerant on deserialize).
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "INPUT" => Some(DMessageType::Input),
            "STOP" => Some(DMessageType::Stop),
            "OUTPUT" => Some(DMessageType::Output),
            _ => None,
        }
    }
}

impl Default for DMessageType {
    fn default() -> Self {
        DMessageType::Input
    }
}

/// Remote result type. Mirrors java `ResultType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ResultType {
    Message,
    Error,
}

impl ResultType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ResultType::Message => "MESSAGE",
            ResultType::Error => "ERROR",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "MESSAGE" => Some(ResultType::Message),
            "ERROR" => Some(ResultType::Error),
            _ => None,
        }
    }
}

impl Default for ResultType {
    fn default() -> Self {
        ResultType::Message
    }
}

/// Fields shared by request + response messages (java `DmqMessage extends
/// QueueMessage` base: message_id / body / error_code / error_msg). Carried
/// inside each variant rather than a shared base struct so the enum is
/// self-contained on the wire.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DmqCommon {
    /// Correlation id (java `message_id`).
    #[serde(default)]
    pub message_id: String,
    /// Business payload (java `body`; the MQ `payload` override returns
    /// `this`, not `body` — see the module doc).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
    /// Error code (java `error_code`, int; 0 = no error).
    #[serde(default)]
    pub error_code: i32,
    /// Error message (java `error_msg`).
    #[serde(default)]
    pub error_msg: String,
}

/// Distributed request message. Mirrors java `DmqRequestMessage`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DmqRequestMessage {
    #[serde(flatten)]
    pub common: DmqCommon,

    #[serde(default = "default_request_type")]
    pub r#type: DMessageType,
    #[serde(default)]
    pub reply_topic: String,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub sender_id: String,
    #[serde(default)]
    pub receiver_id: String,
    #[serde(default)]
    pub enable_stream: bool,
    /// Epoch-seconds expiry (java `expireAt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_at: Option<f64>,
}

fn default_request_type() -> DMessageType {
    DMessageType::Input
}

impl DmqRequestMessage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn message_id(&self) -> &str {
        &self.common.message_id
    }
    pub fn set_message_id(&mut self, id: impl Into<String>) {
        self.common.message_id = id.into();
    }
    pub fn body(&self) -> Option<&Value> {
        self.common.body.as_ref()
    }
    pub fn set_body(&mut self, body: Value) {
        self.common.body = Some(body);
    }
    pub fn error_code(&self) -> i32 {
        self.common.error_code
    }
    pub fn set_error_code(&mut self, code: i32) {
        self.common.error_code = code;
    }
    pub fn error_msg(&self) -> &str {
        &self.common.error_msg
    }
    pub fn set_error_msg(&mut self, msg: impl Into<String>) {
        self.common.error_msg = msg.into();
    }
}

/// Distributed response message. Mirrors java `DmqResponseMessage`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmqResponseMessage {
    #[serde(flatten)]
    pub common: DmqCommon,

    #[serde(default = "default_response_type")]
    pub r#type: DMessageType,
    #[serde(default = "default_response_result_type")]
    pub result_type: ResultType,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub sender_id: String,
    #[serde(default)]
    pub receiver_id: String,
    #[serde(default)]
    pub seq: i32,
    #[serde(default)]
    pub last_chunk: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_at: Option<f64>,
}

/// Java `DmqResponseMessage` defaults `type = DMessageType.OUTPUT` and
/// `resultType = ResultType.MESSAGE` in its field initializers. The serde
/// `#[serde(default = "...")]` attributes above only apply on deserialize (a
/// missing field is filled in); `Default::default()` would otherwise pick
/// `DMessageType::default()` (= `Input`). Implement `Default` manually so
/// constructing a response via [`DmqResponseMessage::new`] matches the java
/// field initializer, and deserialize + construct agree.
impl Default for DmqResponseMessage {
    fn default() -> Self {
        Self {
            common: DmqCommon::default(),
            r#type: DMessageType::Output,
            result_type: ResultType::Message,
            request_id: String::new(),
            sender_id: String::new(),
            receiver_id: String::new(),
            seq: 0,
            last_chunk: false,
            expire_at: None,
        }
    }
}

fn default_response_type() -> DMessageType {
    DMessageType::Output
}

fn default_response_result_type() -> ResultType {
    ResultType::Message
}

impl DmqResponseMessage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn message_id(&self) -> &str {
        &self.common.message_id
    }
    pub fn set_message_id(&mut self, id: impl Into<String>) {
        self.common.message_id = id.into();
    }
    pub fn body(&self) -> Option<&Value> {
        self.common.body.as_ref()
    }
    pub fn set_body(&mut self, body: Value) {
        self.common.body = Some(body);
    }
    pub fn error_code(&self) -> i32 {
        self.common.error_code
    }
    pub fn set_error_code(&mut self, code: i32) {
        self.common.error_code = code;
    }
    pub fn error_msg(&self) -> &str {
        &self.common.error_msg
    }
    pub fn set_error_msg(&mut self, msg: impl Into<String>) {
        self.common.error_msg = msg.into();
    }
    pub fn result_type(&self) -> ResultType {
        self.result_type
    }
    pub fn is_last_chunk(&self) -> bool {
        self.last_chunk
    }
}

/// The union of a distributed request / response message. Mirrors the java
/// `DmqMessage` class hierarchy + `instanceof` dispatch as an enum `match`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "class")]
pub enum DmqMessage {
    /// `class = DmqRequestMessage` (java `getClass().getSimpleName()`).
    #[serde(rename = "DmqRequestMessage")]
    Request(DmqRequestMessage),
    /// `class = DmqResponseMessage`.
    #[serde(rename = "DmqResponseMessage")]
    Response(DmqResponseMessage),
}

impl DmqMessage {
    /// The shared common fields (message_id / body / error_code / error_msg).
    pub fn common(&self) -> &DmqCommon {
        match self {
            DmqMessage::Request(r) => &r.common,
            DmqMessage::Response(r) => &r.common,
        }
    }

    pub fn message_id(&self) -> &str {
        &self.common().message_id
    }

    pub fn is_request(&self) -> bool {
        matches!(self, DmqMessage::Request(_))
    }

    pub fn is_response(&self) -> bool {
        matches!(self, DmqMessage::Response(_))
    }

    pub fn as_request(&self) -> Option<&DmqRequestMessage> {
        match self {
            DmqMessage::Request(r) => Some(r),
            _ => None,
        }
    }

    pub fn as_response(&self) -> Option<&DmqResponseMessage> {
        match self {
            DmqMessage::Response(r) => Some(r),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dmessage_type_roundtrip() {
        assert_eq!(DMessageType::Input.as_str(), "INPUT");
        assert_eq!(DMessageType::from_str("input"), Some(DMessageType::Input));
        assert_eq!(DMessageType::from_str("STOP"), Some(DMessageType::Stop));
        assert_eq!(DMessageType::from_str("nope"), None);
    }

    #[test]
    fn result_type_roundtrip() {
        assert_eq!(ResultType::Message.as_str(), "MESSAGE");
        assert_eq!(ResultType::from_str("error"), Some(ResultType::Error));
        assert_eq!(ResultType::from_str("MESSAGE"), Some(ResultType::Message));
    }

    #[test]
    fn request_message_defaults_match_java() {
        let r = DmqRequestMessage::new();
        assert_eq!(r.r#type, DMessageType::Input);
        assert_eq!(r.reply_topic, "");
        assert_eq!(r.request_id, "");
        assert_eq!(r.enable_stream, false);
        assert_eq!(r.expire_at, None);
    }

    #[test]
    fn response_message_defaults_match_java() {
        let r = DmqResponseMessage::new();
        assert_eq!(r.r#type, DMessageType::Output);
        assert_eq!(r.result_type, ResultType::Message);
        assert_eq!(r.seq, 0);
        assert_eq!(r.last_chunk, false);
    }

    #[test]
    fn dmq_message_enum_dispatch() {
        let req = DmqMessage::Request(DmqRequestMessage::new());
        assert!(req.is_request());
        assert!(!req.is_response());
        assert!(req.as_request().is_some());
        assert!(req.as_response().is_none());

        let resp = DmqMessage::Response(DmqResponseMessage::new());
        assert!(resp.is_response());
        assert!(resp.as_response().is_some());
    }

    #[test]
    fn dmq_message_serializes_class_tag() {
        // The wire format must carry `class = "DmqRequestMessage"` (java
        // MessageSerializer writes `message.getClass().getSimpleName()`).
        let req = DmqMessage::Request(DmqRequestMessage::new());
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["class"], "DmqRequestMessage");

        let resp = DmqMessage::Response(DmqResponseMessage::new());
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["class"], "DmqResponseMessage");
    }
}
