//! Gated tool-call schema: status enum, value object, key constants/helpers,
//! and the session-keyed registry.
//!
//! Mirrors Java `GatedToolCallStatus`, `GatedToolCall`, `GatedToolCallKeys`,
//! `GatedToolCallRegistry`. A gated tool call is one the host has parked
//! pending approval before the MCP server may execute it; the registry tracks
//! these per session.
//!
//! The Java `ConcurrentHashMap`-backed registry is ported as a struct holding a
//! `RwLock<HashMap<..>>` (matching the crate's existing concurrent-map idiom)
//! injected by the controller/agent rather than a global static.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Lifecycle state of a gated tool call - mirrors Java `GatedToolCallStatus`.
///
/// Serialized as the Java enum `name()` (UPPERCASE) for wire parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum GatedToolCallStatus {
    /// Planned; MCP must not run yet; ReactLoop may await release up to a
    /// timeout.
    Waiting,
    /// SA approved; MCP may run with this callId.
    Approved,
    /// Await timed out; foreground continues without this call; same callId
    /// remains resumable on a later `__GATED_TOOL_APPROVE__`.
    Background,
}

impl Default for GatedToolCallStatus {
    fn default() -> Self {
        Self::Waiting
    }
}

/// A parked tool call awaiting host approval - mirrors Java `GatedToolCall`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatedToolCall {
    pub call_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_user_query: Option<String>,
    #[serde(default = "GatedToolCallStatus::default")]
    pub status: GatedToolCallStatus,
}

impl GatedToolCall {
    /// Construct with the given call id and default `Waiting` status.
    ///
    /// Mirrors the Java builder's `callId` requirement; callers must ensure
    /// `call_id` is non-blank (the registry enforces this on `park`).
    pub fn new(call_id: impl Into<String>) -> Self {
        Self {
            call_id: call_id.into(),
            ..Default::default()
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.status == GatedToolCallStatus::Waiting
    }
    pub fn is_approved(&self) -> bool {
        self.status == GatedToolCallStatus::Approved
    }
    pub fn is_background(&self) -> bool {
        self.status == GatedToolCallStatus::Background
    }
    /// Resumable for sticky resume: `Waiting` or `Background` (NOT `Approved` -
    /// approved is considered in-flight, not resumable).
    pub fn is_resumable(&self) -> bool {
        self.is_waiting() || self.is_background()
    }

    /// Return a copy with an updated status - mirrors Java `withStatus`.
    pub fn with_status(&self, next: GatedToolCallStatus) -> Self {
        Self {
            status: next,
            ..self.clone()
        }
    }
}

/// Key constants + helpers for gated tool calls - mirrors Java
/// `GatedToolCallKeys`.
pub struct GatedToolCallKeys;
impl GatedToolCallKeys {
    pub const RESUME_QUERY: &str = "__GATED_TOOL_APPROVE__";
    pub const RESULT_TYPE_TOOL_CALL_GATED: &str = "tool_call_gated";
    pub const OUTPUT_MARKER: &str = "【tool_call_gated】";
    pub const META_PLANNED_TOOL_CALLS: &str = "planned_tool_calls";
    pub const META_GATE_KIND: &str = "gate_kind";
    pub const GATE_KIND_TOOL_CALL: &str = "tool_call_gated";
    pub const META_IS_TASK: &str = "is_task";
    pub const META_PEER_TOOLS: &str = "peer_tools";
    pub const META_PARK_TOOLS: &str = "park_tools";
    pub const RELEASE_TIMEOUT_MS_PROPERTY: &str = "openjiuwen.gated-tool.release-timeout-ms";
    const DEFAULT_RELEASE_TIMEOUT_MS: u64 = 5_000;

    /// Read the release timeout from the env override (ms), clamped to >= 0,
    /// defaulting to 5000ms - mirrors Java `resolveReleaseTimeoutMs`.
    pub fn resolve_release_timeout_ms() -> u64 {
        std::env::var("OPENJIUWEN_GATED_TOOL_RELEASE_TIMEOUT_MS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|v| v.max(0))
            .unwrap_or(Self::DEFAULT_RELEASE_TIMEOUT_MS)
    }

    /// Whether `query` is (or starts with) the gated-tool resume sentinel -
    /// mirrors Java `isResumeQuery`.
    pub fn is_resume_query(query: &str) -> bool {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return false;
        }
        trimmed == Self::RESUME_QUERY || trimmed.starts_with(Self::RESUME_QUERY)
    }

    /// Format the gated-output placeholder text - mirrors Java
    /// `formatGatedOutput`.
    pub fn format_gated_output(summary: Option<&str>) -> String {
        let body = summary.unwrap_or("").trim();
        if body.is_empty() {
            return format!("{}等待中控门控批准", Self::OUTPUT_MARKER);
        }
        if body.contains(Self::OUTPUT_MARKER) {
            return body.to_string();
        }
        format!(
            "{}计划执行工具，等待中控门控批准：{}",
            Self::OUTPUT_MARKER,
            body
        )
    }

    /// Whether an output value looks like gated output - mirrors Java
    /// `looksLikeGatedOutput`.
    pub fn looks_like_gated_output(output: &Value) -> bool {
        let s = value_to_string(output);
        s.contains(Self::OUTPUT_MARKER)
            || s.contains("等待中控门控批准")
            || s.contains(Self::RESULT_TYPE_TOOL_CALL_GATED)
    }

    /// Whether an `is_task` metadata value is truthy - mirrors Java
    /// `isTaskTrue`. Accepts `true`/`"true"`(case-insensitive)/`"1"`.
    pub fn is_task_true(value: &Value) -> bool {
        match value {
            Value::Bool(b) => *b,
            Value::String(s) => s.trim().eq_ignore_ascii_case("true") || s.trim() == "1",
            _ => false,
        }
    }

    /// Whether a result map represents a gated result - mirrors Java
    /// `isGatedResult`.
    pub fn is_gated_result(result_map: &Map<String, Value>) -> bool {
        if result_map.is_empty() {
            return false;
        }
        if let Some(rt) = result_map.get("result_type").and_then(|v| v.as_str()) {
            if rt.eq_ignore_ascii_case(Self::RESULT_TYPE_TOOL_CALL_GATED) {
                return true;
            }
        }
        if Self::has_gate_kind(result_map.get("_meta"))
            || Self::has_gate_kind(result_map.get("metadata"))
        {
            return true;
        }
        Self::looks_like_gated_output(result_map.get("output").unwrap_or(&Value::Null))
            || Self::looks_like_gated_output(result_map.get("response").unwrap_or(&Value::Null))
    }

    fn has_gate_kind(meta: Option<&Value>) -> bool {
        let map = match meta {
            Some(Value::Object(m)) if !m.is_empty() => m,
            _ => return false,
        };
        if let Some(kind) = map.get(Self::META_GATE_KIND) {
            if kind
                .as_str()
                .map(|s| s.eq_ignore_ascii_case(Self::GATE_KIND_TOOL_CALL))
                .unwrap_or(false)
            {
                return true;
            }
        }
        map.get("result_type")
            .and_then(|v| v.as_str())
            .map(|s| s.eq_ignore_ascii_case(Self::RESULT_TYPE_TOOL_CALL_GATED))
            .unwrap_or(false)
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Session-keyed registry of gated tool calls - mirrors Java
/// `GatedToolCallRegistry`. Outer map keyed by session id, inner by call id.
#[derive(Debug, Default)]
pub struct GatedToolCallRegistry {
    inner: RwLock<HashMap<String, HashMap<String, GatedToolCall>>>,
}

impl GatedToolCallRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Park a gated call. Status is normalized to `Waiting` unless already
    /// `Approved` (mirrors Java `park`).
    pub fn park(&self, session_id: &str, mut gated: GatedToolCall) {
        if session_id.trim().is_empty() || gated.call_id.trim().is_empty() {
            return;
        }
        if gated.status != GatedToolCallStatus::Approved {
            gated.status = GatedToolCallStatus::Waiting;
        }
        let mut map = self.inner.write().unwrap();
        map.entry(session_id.to_string())
            .or_default()
            .insert(gated.call_id.clone(), gated);
    }

    /// Atomically mark a parked call `Approved`.
    pub fn approve(&self, session_id: &str, call_id: &str) {
        let mut map = self.inner.write().unwrap();
        if let Some(inner) = map.get_mut(session_id) {
            if let Some(g) = inner.get_mut(call_id) {
                g.status = GatedToolCallStatus::Approved;
            }
        }
    }

    /// Mark a parked call `Background` (does not downgrade `Approved`).
    pub fn mark_background(&self, session_id: &str, call_id: &str) {
        let mut map = self.inner.write().unwrap();
        if let Some(inner) = map.get_mut(session_id) {
            if let Some(g) = inner.get_mut(call_id) {
                if g.status != GatedToolCallStatus::Approved {
                    g.status = GatedToolCallStatus::Background;
                }
            }
        }
    }

    /// Remove a completed call; drops the inner map if empty (mirrors Java
    /// `complete`).
    pub fn complete(&self, session_id: &str, call_id: &str) {
        let mut map = self.inner.write().unwrap();
        if let Some(inner) = map.get_mut(session_id) {
            inner.remove(call_id);
            if inner.is_empty() {
                map.remove(session_id);
            }
        }
    }

    pub fn get(&self, session_id: &str, call_id: &str) -> Option<GatedToolCall> {
        let map = self.inner.read().unwrap();
        map.get(session_id)?.get(call_id).cloned()
    }

    pub fn is_gated(&self, session_id: &str, call_id: &str) -> bool {
        self.get(session_id, call_id).is_some()
    }
    pub fn is_waiting(&self, session_id: &str, call_id: &str) -> bool {
        self.get(session_id, call_id)
            .map_or(false, |g| g.is_waiting())
    }
    pub fn is_approved(&self, session_id: &str, call_id: &str) -> bool {
        self.get(session_id, call_id)
            .map_or(false, |g| g.is_approved())
    }

    /// Whether a call may execute: `true` when not gated, else only if
    /// approved (mirrors Java `mayExecute` default-allow semantic).
    pub fn may_execute(&self, session_id: &str, call_id: &str) -> bool {
        match self.get(session_id, call_id) {
            None => true,
            Some(g) => g.is_approved(),
        }
    }

    /// Snapshot of all gated calls for a session.
    pub fn list(&self, session_id: &str) -> Vec<GatedToolCall> {
        let map = self.inner.read().unwrap();
        map.get(session_id)
            .map_or(Vec::new(), |inner| inner.values().cloned().collect())
    }

    pub fn list_waiting_for_host(
        &self,
        session_id: &str,
        host_task_id: &str,
    ) -> Vec<GatedToolCall> {
        if host_task_id.trim().is_empty() {
            return Vec::new();
        }
        self.list(session_id)
            .into_iter()
            .filter(|g| g.is_waiting() && g.host_task_id.as_deref() == Some(host_task_id))
            .collect()
    }
    pub fn has_waiting_for_host(&self, session_id: &str, host_task_id: &str) -> bool {
        !self
            .list_waiting_for_host(session_id, host_task_id)
            .is_empty()
    }
    pub fn list_approved_for_host(
        &self,
        session_id: &str,
        host_task_id: &str,
    ) -> Vec<GatedToolCall> {
        if host_task_id.trim().is_empty() {
            return Vec::new();
        }
        self.list(session_id)
            .into_iter()
            .filter(|g| g.is_approved() && g.host_task_id.as_deref() == Some(host_task_id))
            .collect()
    }
    pub fn list_resumable(&self, session_id: &str) -> Vec<GatedToolCall> {
        self.list(session_id)
            .into_iter()
            .filter(|g| g.is_resumable())
            .collect()
    }

    pub fn clear_session(&self, session_id: &str) {
        self.inner.write().unwrap().remove(session_id);
    }
}

/// Process-wide default registry (mirrors Java's static singleton). Prefer
/// injecting a [`GatedToolCallRegistry`] via the controller/agent; this is
/// kept for transitional call sites.
pub fn default_registry() -> &'static GatedToolCallRegistry {
    static REGISTRY: OnceLock<GatedToolCallRegistry> = OnceLock::new();
    REGISTRY.get_or_init(GatedToolCallRegistry::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumable_excludes_approved() {
        let mut g = GatedToolCall::new("c1");
        assert!(g.is_resumable()); // Waiting
        g.status = GatedToolCallStatus::Approved;
        assert!(!g.is_resumable());
        g.status = GatedToolCallStatus::Background;
        assert!(g.is_resumable());
    }

    #[test]
    fn with_status_preserves_other_fields() {
        let g = GatedToolCall {
            call_id: "c1".into(),
            tool_name: Some("t".into()),
            ..Default::default()
        };
        let g2 = g.with_status(GatedToolCallStatus::Approved);
        assert_eq!(g2.tool_name, Some("t".into()));
        assert_eq!(g2.status, GatedToolCallStatus::Approved);
    }

    #[test]
    fn resume_query_detection() {
        assert!(GatedToolCallKeys::is_resume_query("__GATED_TOOL_APPROVE__"));
        assert!(GatedToolCallKeys::is_resume_query(
            "__GATED_TOOL_APPROVE__ extra"
        ));
        assert!(!GatedToolCallKeys::is_resume_query("nope"));
        assert!(!GatedToolCallKeys::is_resume_query("   "));
    }

    #[test]
    fn format_gated_output_variants() {
        assert!(GatedToolCallKeys::format_gated_output(None).contains("等待中控门控批准"));
        let with_marker =
            GatedToolCallKeys::format_gated_output(Some("【tool_call_gated】already"));
        assert_eq!(with_marker, "【tool_call_gated】already");
        let plain = GatedToolCallKeys::format_gated_output(Some("do thing"));
        assert!(plain.contains("计划执行工具，等待中控门控批准：do thing"));
    }

    #[test]
    fn is_task_true_variants() {
        assert!(GatedToolCallKeys::is_task_true(&Value::Bool(true)));
        assert!(GatedToolCallKeys::is_task_true(&serde_json::json!("TRUE")));
        assert!(GatedToolCallKeys::is_task_true(&serde_json::json!("1")));
        assert!(!GatedToolCallKeys::is_task_true(&Value::Bool(false)));
        assert!(!GatedToolCallKeys::is_task_true(&Value::Null));
    }

    #[test]
    fn registry_park_normalize_and_approve() {
        let reg = GatedToolCallRegistry::new();
        let mut g = GatedToolCall::new("c1");
        g.status = GatedToolCallStatus::Background;
        reg.park("s1", g);
        // Background coerced to Waiting on park
        assert!(reg.is_waiting("s1", "c1"));
        reg.approve("s1", "c1");
        assert!(reg.is_approved("s1", "c1"));
        assert!(reg.may_execute("s1", "c1"));
        // not gated -> allowed
        assert!(reg.may_execute("s1", "unknown"));
        reg.complete("s1", "c1");
        assert!(!reg.is_gated("s1", "c1"));
    }
}
