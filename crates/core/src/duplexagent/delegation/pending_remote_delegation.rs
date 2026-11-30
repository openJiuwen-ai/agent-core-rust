//! Tracks a remote agent A2A task suspended in `input-required` state. Mirrors
//! Java `PendingRemoteDelegation`.
//!
//! Framework persistence DTO. Application/demo code should use
//! `PendingRemoteView` via `DuplexDelegationSession`.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;

#[derive(Debug, Clone, PartialEq)]
pub struct PendingRemoteDelegation {
    remote_agent_id: String,
    a2a_task_id: Option<String>,
    child_conversation_id: Option<String>,
    pending_prompt: Option<String>,
    remote_base_url: Option<String>,
    mcp_task_id: Option<String>,
    async_mcp_in_flight: bool,
    created_at_ms: i64,
}

impl PendingRemoteDelegation {
    pub fn remote_agent_id(&self) -> &str {
        &self.remote_agent_id
    }
    pub fn a2a_task_id(&self) -> Option<&str> {
        self.a2a_task_id.as_deref()
    }
    pub fn child_conversation_id(&self) -> Option<&str> {
        self.child_conversation_id.as_deref()
    }
    pub fn pending_prompt(&self) -> Option<&str> {
        self.pending_prompt.as_deref()
    }
    pub fn remote_base_url(&self) -> Option<&str> {
        self.remote_base_url.as_deref()
    }
    pub fn mcp_task_id(&self) -> Option<&str> {
        self.mcp_task_id.as_deref()
    }
    pub fn is_async_mcp_in_flight(&self) -> bool {
        self.async_mcp_in_flight
    }
    pub fn created_at_ms(&self) -> i64 {
        self.created_at_ms
    }

    /// Stable child conversation id for a host session + remote agent. Mirrors
    /// Java `buildChildConversationId`.
    pub fn build_child_conversation_id(parent_session_id: &str, agent_id: &str) -> String {
        if parent_session_id.trim().is_empty() {
            return agent_id.to_string();
        }
        if agent_id.trim().is_empty() {
            return parent_session_id.to_string();
        }
        format!(
            "{parent_session_id}{}{agent_id}",
            PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX
        )
    }

    /// Mirror Java `toMap`. Java `map.put(key, value)` writes `null` for an
    /// absent optional field — mirror with `Value::Null` (not `""`).
    pub fn to_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert(
            "remote_agent_id".to_string(),
            Value::String(self.remote_agent_id.clone()),
        );
        map.insert(
            "a2a_task_id".to_string(),
            self.a2a_task_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        map.insert(
            "child_conversation_id".to_string(),
            self.child_conversation_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        map.insert(
            "pending_prompt".to_string(),
            self.pending_prompt
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        map.insert(
            PendingRemoteDelegationKeys::REMOTE_BASE_URL.to_string(),
            self.remote_base_url
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        map.insert(
            "mcp_task_id".to_string(),
            self.mcp_task_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        map.insert(
            "async_mcp_in_flight".to_string(),
            Value::Bool(self.async_mcp_in_flight),
        );
        map.insert(
            "created_at_ms".to_string(),
            Value::Number(self.created_at_ms.into()),
        );
        map
    }

    /// Mirror Java `fromMap`. Returns `None` when `raw` is not an object or
    /// `remote_agent_id` is blank.
    pub fn from_map(raw: &Value) -> Option<Self> {
        let map = raw.as_object()?;
        let remote_agent_id = string_or_none(map.get("remote_agent_id"))?;
        Some(
            PendingRemoteDelegationBuilder {
                remote_agent_id: Some(remote_agent_id),
                a2a_task_id: string_or_none(map.get("a2a_task_id")),
                child_conversation_id: string_or_none(map.get("child_conversation_id")),
                pending_prompt: string_or_none(map.get("pending_prompt")),
                remote_base_url: string_or_none(
                    map.get(PendingRemoteDelegationKeys::REMOTE_BASE_URL),
                ),
                mcp_task_id: string_or_none(map.get("mcp_task_id")),
                async_mcp_in_flight: bool_value(map.get("async_mcp_in_flight")),
                created_at_ms: long_value(map.get("created_at_ms"), 0),
            }
            .build_inner(),
        )
    }

    pub fn builder() -> PendingRemoteDelegationBuilder {
        PendingRemoteDelegationBuilder::default()
    }
}

pub struct PendingRemoteDelegationBuilder {
    remote_agent_id: Option<String>,
    a2a_task_id: Option<String>,
    child_conversation_id: Option<String>,
    pending_prompt: Option<String>,
    remote_base_url: Option<String>,
    mcp_task_id: Option<String>,
    async_mcp_in_flight: bool,
    created_at_ms: i64,
}

impl Default for PendingRemoteDelegationBuilder {
    fn default() -> Self {
        Self {
            remote_agent_id: None,
            a2a_task_id: None,
            child_conversation_id: None,
            pending_prompt: None,
            remote_base_url: None,
            mcp_task_id: None,
            async_mcp_in_flight: false,
            created_at_ms: now_millis(),
        }
    }
}

impl PendingRemoteDelegationBuilder {
    pub fn remote_agent_id(mut self, v: impl Into<String>) -> Self {
        self.remote_agent_id = Some(v.into());
        self
    }
    pub fn a2a_task_id(mut self, v: Option<String>) -> Self {
        self.a2a_task_id = v;
        self
    }
    pub fn child_conversation_id(mut self, v: Option<String>) -> Self {
        self.child_conversation_id = v;
        self
    }
    pub fn pending_prompt(mut self, v: Option<String>) -> Self {
        self.pending_prompt = v;
        self
    }
    pub fn remote_base_url(mut self, v: Option<String>) -> Self {
        self.remote_base_url = v;
        self
    }
    pub fn mcp_task_id(mut self, v: Option<String>) -> Self {
        self.mcp_task_id = v;
        self
    }
    pub fn async_mcp_in_flight(mut self, v: bool) -> Self {
        self.async_mcp_in_flight = v;
        self
    }
    pub fn created_at_ms(mut self, v: i64) -> Self {
        self.created_at_ms = v;
        self
    }

    /// Mirror Java `build()` (throws on blank `remoteAgentId`) as `Result`.
    pub fn build(self) -> Result<PendingRemoteDelegation, BaseError> {
        let id = self
            .remote_agent_id
            .as_deref()
            .map(|s| s.trim())
            .unwrap_or("");
        if id.is_empty() {
            return Err(build_error(StatusCode::Error, "remoteAgentId is required"));
        }
        Ok(self.build_inner())
    }

    fn build_inner(self) -> PendingRemoteDelegation {
        PendingRemoteDelegation {
            remote_agent_id: self.remote_agent_id.unwrap_or_default(),
            a2a_task_id: self.a2a_task_id,
            child_conversation_id: self.child_conversation_id,
            pending_prompt: self.pending_prompt,
            remote_base_url: self.remote_base_url,
            mcp_task_id: self.mcp_task_id,
            async_mcp_in_flight: self.async_mcp_in_flight,
            created_at_ms: self.created_at_ms,
        }
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Mirror Java `stringOrNull`: `None` when absent/null/blank, else `Some`.
fn string_or_none(v: Option<&Value>) -> Option<String> {
    let s = match v? {
        Value::String(s) => s.clone(),
        // Java `if (value == null) return null;` — a JSON null is null, not
        // the literal string "null".
        Value::Null => return None,
        other => other.to_string(),
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Mirror Java `longValue`: `value instanceof Number → number.longValue()`
/// (fractional numbers truncate, out-of-range clamps), null → default, else
/// `Long.parseLong(String.valueOf(value))` with parse failures → default.
fn long_value(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                return i;
            }
            if let Some(u) = n.as_u64() {
                return u as i64;
            }
            if let Some(f) = n.as_f64() {
                return f as i64;
            }
            default
        }
        Some(Value::String(s)) => s.parse::<i64>().unwrap_or(default),
        _ => default,
    }
}

/// Mirror Java `booleanValue`.
fn bool_value(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.parse::<bool>().unwrap_or(false),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builder_round_trip_via_map() {
        let d = PendingRemoteDelegation::builder()
            .remote_agent_id("agent-1")
            .a2a_task_id(Some("a2a-1".to_string()))
            .child_conversation_id(Some("child-1".to_string()))
            .pending_prompt(Some("prompt".to_string()))
            .remote_base_url(Some("http://x".to_string()))
            .mcp_task_id(Some("mcp-1".to_string()))
            .async_mcp_in_flight(true)
            .created_at_ms(123)
            .build()
            .unwrap();
        let map = d.to_map();
        let back = PendingRemoteDelegation::from_map(&Value::Object(map)).unwrap();
        assert_eq!(back.remote_agent_id(), "agent-1");
        assert_eq!(back.a2a_task_id(), Some("a2a-1"));
        assert_eq!(back.mcp_task_id(), Some("mcp-1"));
        assert!(back.is_async_mcp_in_flight());
        assert_eq!(back.created_at_ms(), 123);
        assert_eq!(&back, &d);
    }

    #[test]
    fn build_requires_remote_agent_id() {
        assert!(PendingRemoteDelegation::builder().build().is_err());
        assert!(PendingRemoteDelegation::builder()
            .remote_agent_id("  ")
            .build()
            .is_err());
    }

    #[test]
    fn from_map_non_object_returns_none() {
        assert!(PendingRemoteDelegation::from_map(&json!("x")).is_none());
        assert!(PendingRemoteDelegation::from_map(&json!(null)).is_none());
    }

    #[test]
    fn from_map_missing_remote_agent_id_returns_none() {
        assert!(PendingRemoteDelegation::from_map(&json!({"a2a_task_id": "y"})).is_none());
    }

    #[test]
    fn build_child_conversation_id() {
        assert_eq!(
            PendingRemoteDelegation::build_child_conversation_id("sess-1", "agent-1"),
            "sess-1:delegate:agent-1"
        );
        assert_eq!(
            PendingRemoteDelegation::build_child_conversation_id("", "agent-1"),
            "agent-1"
        );
        assert_eq!(
            PendingRemoteDelegation::build_child_conversation_id("sess-1", ""),
            "sess-1"
        );
    }

    #[test]
    fn to_map_writes_null_for_missing_optionals() {
        // Java `map.put(key, value)` stores `null` for absent fields — not "".
        let d = PendingRemoteDelegation::builder()
            .remote_agent_id("agent-1")
            .build()
            .unwrap();
        let map = d.to_map();
        assert_eq!(map.get("remote_agent_id"), Some(&Value::String("agent-1".to_string())));
        for key in ["a2a_task_id", "child_conversation_id", "pending_prompt", "mcp_task_id"] {
            assert_eq!(map.get(key), Some(&Value::Null), "key {key}");
        }
    }

    #[test]
    fn from_map_null_optional_stays_none() {
        // Java `stringOrNull(null)` → null; a JSON null must not become the
        // literal string "null".
        let d = PendingRemoteDelegation::from_map(&json!({
            "remote_agent_id": "agent-1",
            "a2a_task_id": null,
            "child_conversation_id": null,
            "pending_prompt": null,
            "mcp_task_id": null
        }))
        .unwrap();
        assert_eq!(d.a2a_task_id(), None);
        assert_eq!(d.child_conversation_id(), None);
        assert_eq!(d.pending_prompt(), None);
        assert_eq!(d.mcp_task_id(), None);
    }

    #[test]
    fn from_map_fractional_created_at_truncates_like_java() {
        // Java `Number.longValue()` truncates 3.7 → 3.
        let d = PendingRemoteDelegation::from_map(&json!({
            "remote_agent_id": "agent-1",
            "created_at_ms": 3.7
        }))
        .unwrap();
        assert_eq!(d.created_at_ms(), 3);
        // Non-number, non-parseable string → default 0.
        let d = PendingRemoteDelegation::from_map(&json!({
            "remote_agent_id": "agent-1",
            "created_at_ms": "3.7"
        }))
        .unwrap();
        assert_eq!(d.created_at_ms(), 0);
    }
}
