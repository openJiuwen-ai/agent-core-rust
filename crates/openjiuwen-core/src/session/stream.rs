use serde::{Deserialize, Serialize};

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError};
use crate::workflow::WorkflowChunk;

/// Marker for any streamable schema (Java `com.openjiuwen.core.session.stream.StreamSchema`).
///
/// `WorkflowChunk` (in [`crate::workflow`]) extends this marker, mirroring the
/// Java `core.workflow.WorkflowChunk extends core.session.stream.StreamSchema`
/// cross-package relationship exactly.
pub trait StreamSchema: Send + Sync {}

/// Stream mode for session output.
///
/// Mirrors Java `StreamMode` (an enum whose constants carry `mode` / `desc` /
/// `options`). Rust keeps the three-variant `Copy` enum (used as a `HashMap`
/// key by `StreamWriterManager`) and exposes the Java string metadata via
/// accessors - `options` is always empty for the three default variants (Java
/// parity; the only `StreamMode` instances are the enum constants, whose
/// `options` defaults to an empty map).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamMode {
    Output,
    Trace,
    Custom,
}

impl StreamMode {
    /// The wire string for this mode (Java `getMode()`).
    pub fn mode(self) -> &'static str {
        match self {
            StreamMode::Output => "output",
            StreamMode::Trace => "trace",
            StreamMode::Custom => "custom",
        }
    }

    /// Human-readable description (Java `getDesc()`).
    pub fn desc(self) -> &'static str {
        match self {
            StreamMode::Output => "Standard stream data defined by the framework",
            StreamMode::Trace => "Trace stream data produced by the graph",
            StreamMode::Custom => "Custom stream data defined by the runnable",
        }
    }

    /// Per-mode options (Java `getOptions()`; always empty for the defaults).
    pub fn options(self) -> Map<String, Value> {
        Map::new()
    }

    /// Parse a mode string back to the variant (inverse of `mode()`).
    pub fn from_mode_str(s: &str) -> Option<Self> {
        match s {
            "output" => Some(StreamMode::Output),
            "trace" => Some(StreamMode::Trace),
            "custom" => Some(StreamMode::Custom),
            _ => None,
        }
    }
}

impl std::fmt::Display for StreamMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.mode())
    }
}

/// Output schema — standard stream chunk format.
///
/// Wire key is `type` (java `OutputSchema.type`), same convention as
/// [`crate::controller::schema::ControllerOutputChunk`]. Without the rename the
/// JNI `StreamFrame::Raw` path shipped `{"type_":...}`, and java's Jackson
/// `hydrateControllerChunk` rejected the frame as an unrecognized field before
/// the `maybeHydrateOutputSchema` fallback could read it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OutputSchema {
    #[serde(rename = "type")]
    pub type_: String,
    pub index: u32,
    pub payload: serde_json::Value,
}

impl OutputSchema {
    pub fn new(type_: &str, index: u32, payload: serde_json::Value) -> Self {
        Self {
            type_: type_.to_string(),
            index,
            payload,
        }
    }

    pub fn llm_output(content: &str) -> Self {
        Self::new(
            "llm_output",
            0,
            serde_json::json!({
                "content": content,
                "result_type": "answer",
            }),
        )
    }

    pub fn llm_reasoning(content: &str) -> Self {
        Self::new(
            "llm_reasoning",
            0,
            serde_json::json!({
                "content": content,
                "result_type": "answer",
            }),
        )
    }

    pub fn tool_call(
        tool_name: &str,
        tool_args: serde_json::Value,
        tool_call_id: Option<&str>,
    ) -> Self {
        Self::new(
            "tool_call",
            0,
            serde_json::json!({
                "tool_name": tool_name,
                "tool_args": tool_args,
                "tool_call_id": tool_call_id,
            }),
        )
    }

    pub fn tool_result(
        tool_name: &str,
        tool_result: &str,
        tool_args: serde_json::Value,
        tool_call_id: Option<&str>,
    ) -> Self {
        Self::new(
            "tool_result",
            0,
            serde_json::json!({
                "tool_name": tool_name,
                "tool_result": tool_result,
                "tool_args": tool_args,
                "tool_call_id": tool_call_id,
            }),
        )
    }

    pub fn answer(output: &str) -> Self {
        Self::new(
            "answer",
            0,
            serde_json::json!({
                "output": output,
                "result_type": "answer",
            }),
        )
    }

    pub fn error(message: &str) -> Self {
        Self::new(
            "error",
            0,
            serde_json::json!({
                "output": message,
                "result_type": "error",
            }),
        )
    }

    pub fn llm_usage(usage: &crate::foundation::llm::usage::UsageMetadata) -> Self {
        Self::new("llm_usage", 0, usage.to_json())
    }

    /// Factory from a `Map` (Java `OutputSchema.fromMap`). `type` defaults to
    /// empty string, `index` to 0, `payload` to `null` when absent or
    /// non-coercible - lenient vs Java's `ClassCastException` (Rust idiom).
    pub fn from_map(data: &Map<String, Value>) -> Self {
        let type_ = data
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let index = data.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let payload = data.get("payload").cloned().unwrap_or(Value::Null);
        Self {
            type_,
            index,
            payload,
        }
    }

    /// Inverse of `from_map`.
    pub fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("type".into(), Value::String(self.type_.clone()));
        m.insert("index".into(), Value::from(self.index));
        m.insert("payload".into(), self.payload.clone());
        m
    }
}

impl StreamSchema for OutputSchema {}
impl WorkflowChunk for OutputSchema {}

/// Trace stream schema (Java `TraceSchema implements WorkflowChunk`). Mutable
/// `type` + `payload`; folds to an `OutputSchema` frame (`type_ = "trace"`) at
/// the channel boundary - see the folding note in `stream_emitter.rs`.
#[derive(Debug, Clone)]
pub struct TraceSchema {
    type_: String,
    payload: Value,
}

impl TraceSchema {
    pub fn new(type_: &str, payload: Value) -> Self {
        Self {
            type_: type_.to_string(),
            payload,
        }
    }
    pub fn type_(&self) -> &str {
        &self.type_
    }
    pub fn payload(&self) -> &Value {
        &self.payload
    }
    pub fn set_type(&mut self, type_: &str) {
        self.type_ = type_.to_string();
    }
    pub fn set_payload(&mut self, payload: Value) {
        self.payload = payload;
    }

    /// Factory from a `Map` (Java `TraceSchema.fromMap`).
    pub fn from_map(data: &Map<String, Value>) -> Result<Self, BaseError> {
        if data.is_empty() {
            // Java throws IllegalArgumentException("data is null") on null; an
            // empty map is the closest Rust analog (no null Map).
            return Err(build_error(
                crate::common::exception::StatusCode::Error,
                "data is null",
            ));
        }
        let type_ = data
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let payload = data.get("payload").cloned().unwrap_or(Value::Null);
        Ok(Self { type_, payload })
    }

    /// Fold into an `OutputSchema` trace frame (preserves sub-type + payload).
    pub fn into_output(self) -> OutputSchema {
        OutputSchema::new(
            "trace",
            0,
            serde_json::json!({ "type": self.type_, "payload": self.payload }),
        )
    }
}

impl StreamSchema for TraceSchema {}
impl WorkflowChunk for TraceSchema {}

/// Custom stream schema (Java `CustomSchema implements WorkflowChunk`). Mutable
/// bag of arbitrary properties; folds to an `OutputSchema` frame
/// (`type_ = "custom"`) at the channel boundary.
#[derive(Debug, Clone, Default)]
pub struct CustomSchema {
    properties: Map<String, Value>,
}

impl CustomSchema {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_properties(properties: Map<String, Value>) -> Self {
        Self { properties }
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.properties.get(key)
    }
    pub fn put(&mut self, key: &str, value: Value) {
        self.properties.insert(key.to_string(), value);
    }
    pub fn properties(&self) -> &Map<String, Value> {
        &self.properties
    }

    /// Factory from a `Map` (Java `CustomSchema.fromMap`); defensive copy.
    pub fn from_map(data: Map<String, Value>) -> Self {
        Self { properties: data }
    }

    /// Fold into an `OutputSchema` custom frame (payload = the property bag).
    pub fn into_output(self) -> OutputSchema {
        OutputSchema::new("custom", 0, Value::Object(self.properties))
    }
}

impl StreamSchema for CustomSchema {}
impl WorkflowChunk for CustomSchema {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::usage::UsageMetadata;

    #[test]
    fn output_schema_llm_output() {
        let schema = OutputSchema::llm_output("hello world");
        assert_eq!(schema.type_, "llm_output");
        assert_eq!(schema.payload["content"], "hello world");
        assert_eq!(schema.payload["result_type"], "answer");
    }

    #[test]
    fn output_schema_answer() {
        let schema = OutputSchema::answer("final result");
        assert_eq!(schema.type_, "answer");
        assert_eq!(schema.payload["output"], "final result");
    }

    #[test]
    fn output_schema_error() {
        let schema = OutputSchema::error("something went wrong");
        assert_eq!(schema.type_, "error");
        assert_eq!(schema.payload["result_type"], "error");
    }

    #[test]
    fn output_schema_tool_call() {
        let schema =
            OutputSchema::tool_call("search", serde_json::json!({"q": "rust"}), Some("call_123"));
        assert_eq!(schema.type_, "tool_call");
        assert_eq!(schema.payload["tool_name"], "search");
        assert_eq!(schema.payload["tool_call_id"], "call_123");
    }

    #[test]
    fn output_schema_tool_result() {
        let schema = OutputSchema::tool_result(
            "search",
            "found 3 results",
            serde_json::json!({"q": "rust"}),
            Some("call_123"),
        );
        assert_eq!(schema.type_, "tool_result");
        assert_eq!(schema.payload["tool_result"], "found 3 results");
        assert_eq!(schema.payload["tool_call_id"], "call_123");
    }

    #[test]
    fn output_schema_llm_usage() {
        let usage = UsageMetadata::new(100, 200);
        let schema = OutputSchema::llm_usage(&usage);
        assert_eq!(schema.type_, "llm_usage");
        assert_eq!(schema.payload["total_tokens"], 300);
    }

    #[test]
    fn output_schema_serde_roundtrip() {
        let schema = OutputSchema::answer("test");
        let json = serde_json::to_string(&schema).unwrap();
        let back: OutputSchema = serde_json::from_str(&json).unwrap();
        assert_eq!(schema, back);
    }

    /// Wire JSON must use `type`, not the rust `type_` ident. The JNI
    /// `StreamFrame::Raw` path serializes this struct whole and java's
    /// `hydrateControllerChunk` runs first with Jackson strict-field mode —
    /// a `type_` key made it throw `Unrecognized field "type_"` on every
    /// `TextBlockDelta` frame instead of falling through to
    /// `maybeHydrateOutputSchema`.
    #[test]
    fn output_schema_serde_uses_type_not_type_underscore() {
        let schema = OutputSchema::llm_output("你好");
        let v = serde_json::to_value(&schema).unwrap();
        assert!(
            v.get("type").is_some(),
            "top-level key must be `type`, got {v}"
        );
        assert!(
            v.get("type_").is_none(),
            "must not emit rust field name type_"
        );
        assert_eq!(v["type"], "llm_output");
    }

    #[test]
    fn stream_mode_accessors_and_parse() {
        assert_eq!(StreamMode::Output.mode(), "output");
        assert_eq!(StreamMode::Trace.mode(), "trace");
        assert_eq!(StreamMode::Custom.mode(), "custom");
        assert!(StreamMode::Output.desc().contains("Standard"));
        assert!(StreamMode::Trace.desc().contains("Trace"));
        assert!(StreamMode::Custom.desc().contains("Custom"));
        assert!(StreamMode::Output.options().is_empty());
        // round-trip
        for m in [StreamMode::Output, StreamMode::Trace, StreamMode::Custom] {
            assert_eq!(StreamMode::from_mode_str(m.mode()), Some(m));
        }
        assert_eq!(StreamMode::from_mode_str("nope"), None);
        assert_eq!(format!("{}", StreamMode::Trace), "trace");
    }

    #[test]
    fn output_schema_from_map_and_to_map_roundtrip() {
        let mut m = Map::new();
        m.insert("type".into(), Value::String("answer".into()));
        m.insert("index".into(), Value::from(2));
        m.insert("payload".into(), serde_json::json!({"output": "hi"}));
        let schema = OutputSchema::from_map(&m);
        assert_eq!(schema.type_, "answer");
        assert_eq!(schema.index, 2);
        assert_eq!(schema.payload["output"], "hi");
        // round-trip
        let back = schema.to_map();
        assert_eq!(back["type"], "answer");
        assert_eq!(back["index"], 2);
        assert_eq!(back["payload"]["output"], "hi");
        // lenient defaults
        let empty = OutputSchema::from_map(&Map::new());
        assert_eq!(empty.type_, "");
        assert_eq!(empty.index, 0);
        assert!(empty.payload.is_null());
    }

    #[test]
    fn trace_schema_from_map_and_into_output() {
        let mut m = Map::new();
        m.insert("type".into(), Value::String("span".into()));
        m.insert("payload".into(), serde_json::json!({"id": 1}));
        let ts = TraceSchema::from_map(&m).expect("from_map");
        assert_eq!(ts.type_(), "span");
        assert_eq!(ts.payload()["id"], 1);
        let out = ts.into_output();
        assert_eq!(out.type_, "trace");
        assert_eq!(out.payload["type"], "span");
        assert_eq!(out.payload["payload"]["id"], 1);
        // empty map -> error (Java null-data parity).
        assert!(TraceSchema::from_map(&Map::new()).is_err());
    }

    #[test]
    fn custom_schema_from_map_and_into_output() {
        let mut m = Map::new();
        m.insert("k".into(), serde_json::json!(42));
        let cs = CustomSchema::from_map(m);
        assert_eq!(cs.get("k"), Some(&serde_json::json!(42)));
        let out = cs.into_output();
        assert_eq!(out.type_, "custom");
        assert_eq!(out.payload["k"], 42);
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/stream.rs 的
// CustomSchema 用例挪入（session 子模块收 pub(crate)）——
#[cfg(test)]
mod migrate_tests {
    use super::*;
    use serde_json::{Map, json};

    #[test]
    fn custom_schema_properties() {
        let mut m = Map::new();
        m.insert("name".into(), json!("Alice"));
        m.insert("age".into(), json!(30));
        let schema = CustomSchema::from_map(m);
        assert_eq!(schema.get("name"), Some(&json!("Alice")));
        assert_eq!(schema.get("age"), Some(&json!(30)));
        assert_eq!(schema.get("non_existent"), None);
    }
}
