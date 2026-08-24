use serde::{Deserialize, Serialize};

/// Token usage metadata from LLM response.
///
/// Mirrors java `com.openjiuwen.core.foundation.llm.schema.UsageMetadata`.
/// The first five fields (`input_tokens` / `output_tokens` / `total_tokens` /
/// `cache_tokens` / `model_name`) are the OpenAI usage counters populated by
/// the rust client when parsing a response. The remaining seven
/// (`code` / `err_msg` / `prompt` / `task_id` / `total_latency` /
/// `first_token_time` / `request_start_time`) are telemetry / monitoring
/// fields the java business layer populates (latency, first-token timing,
/// task correlation, error status); rust carries them for JSON transit so
/// they are not silently dropped at the serde boundary, but does not
/// populate them itself. `skip_serializing_if = "Option::is_none"` mirrors
/// java `@JsonInclude(NON_NULL)`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageMetadata {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
    #[serde(default)]
    pub cache_tokens: u64,
    #[serde(default)]
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err_msg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_latency: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_token_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_start_time: Option<String>,
}

impl UsageMetadata {
    pub fn new(input: u64, output: u64) -> Self {
        Self {
            input_tokens: input,
            output_tokens: output,
            total_tokens: input + output,
            cache_tokens: 0,
            model_name: String::new(),
            code: None,
            err_msg: None,
            prompt: None,
            task_id: None,
            total_latency: None,
            first_token_time: None,
            request_start_time: None,
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        map.insert("input_tokens".into(), self.input_tokens.into());
        map.insert("output_tokens".into(), self.output_tokens.into());
        map.insert("total_tokens".into(), self.total_tokens.into());
        map.insert("cache_tokens".into(), self.cache_tokens.into());
        map.insert("model_name".into(), self.model_name.clone().into());
        if let Some(v) = self.code {
            map.insert("code".into(), v.into());
        }
        if let Some(v) = &self.err_msg {
            map.insert("err_msg".into(), v.clone().into());
        }
        if let Some(v) = &self.prompt {
            map.insert("prompt".into(), v.clone().into());
        }
        if let Some(v) = &self.task_id {
            map.insert("task_id".into(), v.clone().into());
        }
        if let Some(v) = self.total_latency {
            map.insert("total_latency".into(), v.into());
        }
        if let Some(v) = &self.first_token_time {
            map.insert("first_token_time".into(), v.clone().into());
        }
        if let Some(v) = &self.request_start_time {
            map.insert("request_start_time".into(), v.clone().into());
        }
        serde_json::Value::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_metadata_new() {
        let u = UsageMetadata::new(100, 200);
        assert_eq!(u.input_tokens, 100);
        assert_eq!(u.output_tokens, 200);
        assert_eq!(u.total_tokens, 300);
        assert_eq!(u.cache_tokens, 0);
    }

    #[test]
    fn usage_metadata_to_json() {
        let u = UsageMetadata::new(50, 150);
        let json = u.to_json();
        assert_eq!(json["input_tokens"], 50);
        assert_eq!(json["total_tokens"], 200);
    }

    #[test]
    fn usage_metadata_serde_roundtrip() {
        let u = UsageMetadata::new(10, 20);
        let json = serde_json::to_string(&u).unwrap();
        let back: UsageMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(u, back);
    }

    #[test]
    fn usage_metadata_telemetry_fields_transit() {
        // java business layer fills the seven telemetry fields; rust must
        // carry them through the serde boundary without loss.
        let json = r#"{
            "input_tokens": 12, "output_tokens": 34, "total_tokens": 46,
            "cache_tokens": 0, "model_name": "glm-4",
            "code": 0, "err_msg": "", "prompt": "hi",
            "task_id": "t-1", "total_latency": 1.5,
            "first_token_time": "2026-07-24T10:00:00",
            "request_start_time": "2026-07-24T09:59:59"
        }"#;
        let u: UsageMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(u.code, Some(0));
        assert_eq!(u.err_msg.as_deref(), Some(""));
        assert_eq!(u.prompt.as_deref(), Some("hi"));
        assert_eq!(u.task_id.as_deref(), Some("t-1"));
        assert_eq!(u.total_latency, Some(1.5));
        assert_eq!(u.first_token_time.as_deref(), Some("2026-07-24T10:00:00"));
        assert_eq!(u.request_start_time.as_deref(), Some("2026-07-24T09:59:59"));
        // Re-serialize and the telemetry keys survive (skip_serializing_if
        // only drops None, not populated values).
        let back = serde_json::to_string(&u).unwrap();
        assert!(
            back.contains("\"total_latency\":1.5"),
            "total_latency lost: {}",
            back
        );
        assert!(
            back.contains("\"task_id\":\"t-1\""),
            "task_id lost: {}",
            back
        );
    }

    #[test]
    fn usage_metadata_to_json_skips_none_telemetry() {
        // new() leaves telemetry fields None; to_json must omit them
        // (mirrors java @JsonInclude(NON_NULL)) rather than emit nulls.
        let u = UsageMetadata::new(1, 2);
        let json = u.to_json();
        assert!(json.get("code").is_none(), "None telemetry must be absent");
        assert!(json.get("total_latency").is_none());
        assert_eq!(json["input_tokens"], 1);
    }

    #[test]
    fn usage_metadata_serde_roundtrip_with_telemetry() {
        let mut u = UsageMetadata::new(10, 20);
        u.code = Some(0);
        u.total_latency = Some(0.5);
        u.task_id = Some("t-9".into());
        let json = serde_json::to_string(&u).unwrap();
        let back: UsageMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(u, back);
    }
}
