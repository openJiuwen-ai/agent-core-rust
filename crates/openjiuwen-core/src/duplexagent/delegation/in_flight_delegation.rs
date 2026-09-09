//! Tracks a remote tool call that has been dispatched but not yet completed.
//!
//! Mirrors Java `InFlightDelegation`: a framework persistence DTO with a
//! builder, `to_map`/`from_map` (de)serialization, and a
//! `with_placeholder_committed` copy helper. Application/demo code should not
//! build this type directly.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};

#[derive(Debug, Clone, PartialEq)]
pub struct InFlightDelegation {
    call_id: String,
    tool_name: String,
    user_query: Option<String>,
    host_task_id: Option<String>,
    ua_turn_seq: i32,
    placeholder_committed: bool,
    started_at_ms: i64,
}

impl InFlightDelegation {
    pub fn call_id(&self) -> &str {
        &self.call_id
    }
    pub fn tool_name(&self) -> &str {
        &self.tool_name
    }
    pub fn user_query(&self) -> Option<&str> {
        self.user_query.as_deref()
    }
    pub fn host_task_id(&self) -> Option<&str> {
        self.host_task_id.as_deref()
    }
    pub fn ua_turn_seq(&self) -> i32 {
        self.ua_turn_seq
    }
    pub fn is_placeholder_committed(&self) -> bool {
        self.placeholder_committed
    }
    pub fn started_at_ms(&self) -> i64 {
        self.started_at_ms
    }

    /// True when `host_task_id` is a real React task id (non-null, non-blank).
    /// Mirrors Java `isUsableHostTaskId`.
    pub fn is_usable_host_task_id(host_task_id: Option<&str>) -> bool {
        host_task_id.is_some_and(|s| !s.trim().is_empty())
    }
    /// Copy with an updated `placeholder_committed` flag - mirrors Java
    /// `withPlaceholderCommitted`.
    pub fn with_placeholder_committed(&self, committed: bool) -> Self {
        Self {
            placeholder_committed: committed,
            ..self.clone()
        }
    }

    pub fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("call_id".to_string(), Value::String(self.call_id.clone()));
        m.insert(
            "tool_name".to_string(),
            Value::String(self.tool_name.clone()),
        );
        m.insert(
            "user_query".to_string(),
            self.user_query
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        m.insert(
            "host_task_id".to_string(),
            self.host_task_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        m.insert("ua_turn_seq".to_string(), Value::from(self.ua_turn_seq));
        m.insert(
            "placeholder_committed".to_string(),
            Value::Bool(self.placeholder_committed),
        );
        m.insert("started_at_ms".to_string(), Value::from(self.started_at_ms));
        m
    }

    /// Deserialize from a JSON object - mirrors Java `fromMap`. Returns `None`
    /// when the input is not an object, or `call_id`/`tool_name` is blank.
    pub fn from_map(raw: &Value) -> Option<Self> {
        let map = raw.as_object()?;
        let call_id = string_or_none(map.get("call_id"))?;
        let tool_name = string_or_none(map.get("tool_name"))?;
        Some(
            InFlightDelegationBuilder {
                call_id: Some(call_id),
                tool_name: Some(tool_name),
                user_query: string_or_none(map.get("user_query")),
                host_task_id: string_or_none(map.get("host_task_id")),
                ua_turn_seq: int_value(map.get("ua_turn_seq"), -1),
                placeholder_committed: bool_value(map.get("placeholder_committed")),
                started_at_ms: long_value(map.get("started_at_ms"), 0),
            }
            .build_inner(),
        )
    }

    pub fn builder() -> InFlightDelegationBuilder {
        InFlightDelegationBuilder::default()
    }
}

pub struct InFlightDelegationBuilder {
    call_id: Option<String>,
    tool_name: Option<String>,
    user_query: Option<String>,
    host_task_id: Option<String>,
    ua_turn_seq: i32,
    placeholder_committed: bool,
    started_at_ms: i64,
}

impl Default for InFlightDelegationBuilder {
    fn default() -> Self {
        Self {
            call_id: None,
            tool_name: None,
            user_query: None,
            host_task_id: None,
            ua_turn_seq: -1,
            placeholder_committed: false,
            started_at_ms: now_millis(),
        }
    }
}

impl InFlightDelegationBuilder {
    pub fn call_id(mut self, call_id: impl Into<String>) -> Self {
        self.call_id = Some(call_id.into());
        self
    }
    pub fn tool_name(mut self, tool_name: impl Into<String>) -> Self {
        self.tool_name = Some(tool_name.into());
        self
    }
    pub fn user_query(mut self, user_query: Option<String>) -> Self {
        self.user_query = user_query;
        self
    }
    pub fn host_task_id(mut self, host_task_id: Option<String>) -> Self {
        self.host_task_id = host_task_id;
        self
    }
    pub fn ua_turn_seq(mut self, ua_turn_seq: i32) -> Self {
        self.ua_turn_seq = ua_turn_seq;
        self
    }
    pub fn placeholder_committed(mut self, placeholder_committed: bool) -> Self {
        self.placeholder_committed = placeholder_committed;
        self
    }
    pub fn started_at_ms(mut self, started_at_ms: i64) -> Self {
        self.started_at_ms = started_at_ms;
        self
    }

    /// Build, requiring non-blank `call_id` and `tool_name` - mirrors Java
    /// `build()` which throws `IllegalArgumentException` otherwise. Java
    /// validates with `isBlank()` but stores the *raw* (untrimmed) value.
    pub fn build(self) -> Result<InFlightDelegation, BaseError> {
        let call_id = self.call_id.unwrap_or_default();
        if call_id.trim().is_empty() {
            return Err(build_error(StatusCode::Error, "callId is required"));
        }
        let tool_name = self.tool_name.unwrap_or_default();
        if tool_name.trim().is_empty() {
            return Err(build_error(StatusCode::Error, "toolName is required"));
        }
        Ok(InFlightDelegation {
            call_id,
            tool_name,
            user_query: self.user_query,
            host_task_id: self.host_task_id,
            ua_turn_seq: self.ua_turn_seq,
            placeholder_committed: self.placeholder_committed,
            started_at_ms: self.started_at_ms,
        })
    }

    /// Build without validation (used by `from_map`/`merge_delegations` where
    /// inputs are trusted).
    pub(crate) fn build_inner(self) -> InFlightDelegation {
        InFlightDelegation {
            call_id: self.call_id.unwrap_or_default(),
            tool_name: self.tool_name.unwrap_or_default(),
            user_query: self.user_query,
            host_task_id: self.host_task_id,
            ua_turn_seq: self.ua_turn_seq,
            placeholder_committed: self.placeholder_committed,
            started_at_ms: self.started_at_ms,
        }
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Java `stringOrNull`: `None` when absent/null/blank, else `Some` of the raw
/// (non-trimmed) text. Java runs `String.valueOf(value)` so any scalar type
/// stringifies (numbers/bools included) - mirror that instead of only
/// accepting JSON strings.
fn string_or_none(v: Option<&Value>) -> Option<String> {
    let v = v?;
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Null => return None,
        other => other.to_string(),
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Java `intValue`: `Number.intValue()` (truncates floats), else parse the
/// stringified value, else default.
fn int_value(v: Option<&Value>, default: i32) -> i32 {
    match v {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i as i32
            } else if let Some(f) = n.as_f64() {
                f as i32
            } else {
                default
            }
        }
        Some(Value::String(s)) => s.parse().unwrap_or(default),
        _ => default,
    }
}

/// Java `longValue`: `Number.longValue()` (truncates floats), else parse the
/// stringified value, else default.
fn long_value(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(f) = n.as_f64() {
                f as i64
            } else {
                default
            }
        }
        Some(Value::String(s)) => s.parse().unwrap_or(default),
        _ => default,
    }
}

fn bool_value(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_round_trip() {
        let d = InFlightDelegation::builder()
            .call_id("c1")
            .tool_name("remote_tool")
            .user_query(Some("hello".to_string()))
            .host_task_id(Some("t-1".to_string()))
            .ua_turn_seq(3)
            .placeholder_committed(false)
            .started_at_ms(12345)
            .build()
            .unwrap();
        assert_eq!(d.call_id(), "c1");
        assert_eq!(d.tool_name(), "remote_tool");
        assert_eq!(d.user_query(), Some("hello"));
        assert_eq!(d.ua_turn_seq(), 3);
        assert_eq!(d.started_at_ms(), 12345);

        let map = d.to_map();
        let back = InFlightDelegation::from_map(&Value::Object(map)).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn builder_requires_call_id_and_tool_name() {
        assert!(InFlightDelegation::builder()
            .tool_name("t")
            .build()
            .is_err());
        assert!(InFlightDelegation::builder().call_id("c").build().is_err());
    }

    #[test]
    fn from_map_rejects_missing_or_blank_required() {
        assert!(InFlightDelegation::from_map(&Value::Null).is_none());
        let mut m = Map::new();
        m.insert("call_id".to_string(), Value::String("  ".to_string()));
        m.insert("tool_name".to_string(), Value::String("t".to_string()));
        assert!(InFlightDelegation::from_map(&Value::Object(m)).is_none());
    }

    #[test]
    fn with_placeholder_committed_copies() {
        let d = InFlightDelegation::builder()
            .call_id("c1")
            .tool_name("t")
            .started_at_ms(1)
            .build()
            .unwrap();
        assert!(!d.is_placeholder_committed());
        let d2 = d.with_placeholder_committed(true);
        assert!(d2.is_placeholder_committed());
        assert_eq!(d2.call_id(), "c1");
        assert!(!d.is_placeholder_committed()); // original unchanged
    }

    #[test]
    fn from_map_parses_numbers_and_bools() {
        let mut m = Map::new();
        m.insert("call_id".to_string(), Value::String("c1".to_string()));
        m.insert("tool_name".to_string(), Value::String("t".to_string()));
        m.insert("ua_turn_seq".to_string(), Value::from(7));
        m.insert(
            "placeholder_committed".to_string(),
            Value::String("true".to_string()),
        );
        m.insert("started_at_ms".to_string(), Value::from(999));
        let d = InFlightDelegation::from_map(&Value::Object(m)).unwrap();
        assert_eq!(d.ua_turn_seq(), 7);
        assert!(d.is_placeholder_committed());
        assert_eq!(d.started_at_ms(), 999);
    }
}
