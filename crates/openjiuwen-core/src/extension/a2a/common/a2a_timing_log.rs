//! Structured A2A client/server performance spans — mirrors Java
//! `com.openjiuwen.extensions.a2a.common.A2aTimingLog`.
//!
//! Log prefix `[A2A-TIMING]` is grep-friendly for latency analysis alongside
//! `[A2A-JSON]` protocol traces.
//!
//! Call sites (2026-08-31): client `A2aRemoteClient::{invoke,stream}`
//! (`runner/remoteclient/mod.rs` client_span + invoke/message_sent/
//! terminal_event/invoke_complete marks) and server dispatch `json_rpc_transport_wrapper`
//! (`request_received` / `request_complete` / `stream_first_event` /
//! `stream_complete` phases) plus executor `RustA2aExecutor::execute`
//! (`executor_start` / `executor_complete` / `executor_failed`).

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::Value;

/// Start a client-side timing span (subject = agent name).
pub fn client_span(agent_name: impl Into<String>) -> Span {
    Span::new("client", agent_name.into())
}

/// Start a server-side timing span (subject = task id).
pub fn server_span(task_id: impl Into<String>) -> Span {
    Span::new("server", task_id.into())
}

pub fn log_client_phase(
    agent_name: &str,
    phase: &str,
    since_start_ms: u64,
    phase_duration_ms: Option<u64>,
    extra: &BTreeMap<String, Value>,
) {
    log_phase("client", agent_name, phase, since_start_ms, phase_duration_ms, extra);
}

pub fn log_server_phase(
    task_id: &str,
    phase: &str,
    since_start_ms: u64,
    phase_duration_ms: Option<u64>,
    extra: &BTreeMap<String, Value>,
) {
    log_phase("server", task_id, phase, since_start_ms, phase_duration_ms, extra);
}

fn log_phase(
    side: &str,
    subject: &str,
    phase: &str,
    since_start_ms: u64,
    phase_duration_ms: Option<u64>,
    extra: &BTreeMap<String, Value>,
) {
    let mut parts: Vec<String> = Vec::new();
    parts.push(format!("side={side}"));
    parts.push(format!("phase={phase}"));
    if !subject.trim().is_empty() {
        if side == "client" {
            parts.push(format!("agent={subject}"));
        } else {
            parts.push(format!("taskId={subject}"));
        }
    }
    parts.push(format!("since_start_ms={since_start_ms}"));
    if let Some(d) = phase_duration_ms {
        parts.push(format!("duration_ms={d}"));
    }
    for (key, value) in extra {
        if !value.is_null() {
            let rendered = match value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            parts.push(format!("{key}={rendered}"));
        }
    }
    log::info!("[A2A-TIMING] {}", parts.join(", "));
}

/// Lightweight stopwatch for a single A2A invocation — Java `A2aTimingLog.Span`.
pub struct Span {
    side: String,
    subject: String,
    start: Instant,
    last_mark: Instant,
}

impl Span {
    fn new(side: &str, subject: String) -> Self {
        let now = Instant::now();
        Self {
            side: side.to_string(),
            subject,
            start: now,
            last_mark: now,
        }
    }

    pub fn mark(&mut self, phase: &str) {
        self.mark_with(phase, &BTreeMap::new());
    }

    pub fn mark_with(&mut self, phase: &str, extra: &BTreeMap<String, Value>) {
        let now = Instant::now();
        let since_start_ms = elapsed_ms(self.start, now);
        let phase_duration_ms = elapsed_ms(self.last_mark, now);
        self.last_mark = now;
        if self.side == "client" {
            log_client_phase(
                &self.subject,
                phase,
                since_start_ms,
                Some(phase_duration_ms),
                extra,
            );
        } else {
            log_server_phase(
                &self.subject,
                phase,
                since_start_ms,
                Some(phase_duration_ms),
                extra,
            );
        }
    }

    pub fn elapsed_since_start_ms(&self) -> u64 {
        elapsed_ms(self.start, Instant::now())
    }

    pub fn complete(&mut self, phase: &str) {
        self.complete_with(phase, &BTreeMap::new());
    }

    pub fn complete_with(&mut self, phase: &str, extra: &BTreeMap<String, Value>) {
        let now = Instant::now();
        let since_start_ms = elapsed_ms(self.start, now);
        let phase_duration_ms = elapsed_ms(self.last_mark, now);
        if self.side == "client" {
            log_client_phase(
                &self.subject,
                phase,
                since_start_ms,
                Some(phase_duration_ms),
                extra,
            );
        } else {
            log_server_phase(
                &self.subject,
                phase,
                since_start_ms,
                Some(phase_duration_ms),
                extra,
            );
        }
    }
}

/// Java `A2aTimingLog.extra(key, value)` — skips null values.
pub fn extra_kv(key: impl Into<String>, value: Option<Value>) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    if let Some(v) = value {
        if !v.is_null() {
            map.insert(key.into(), v);
        }
    }
    map
}

/// Java `A2aTimingLog.extra(Map)` — copies non-null entries.
pub fn extra_map(source: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    source
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Controllable correlation fields for log parsers (prefer over timestamp windows).
pub fn message_correlation(
    task_id: Option<&str>,
    context_id: Option<&str>,
    message_id: Option<&str>,
) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    put_if_present(&mut map, "taskId", task_id);
    put_if_present(&mut map, "contextId", context_id);
    put_if_present(&mut map, "messageId", message_id);
    map
}

fn put_if_present(map: &mut BTreeMap<String, Value>, key: &str, value: Option<&str>) {
    if let Some(v) = value {
        if !v.trim().is_empty() {
            map.insert(key.to_string(), Value::String(v.to_string()));
        }
    }
}

fn elapsed_ms(start: Instant, end: Instant) -> u64 {
    end.duration_since(start).as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn message_correlation_skips_blank() {
        let m = message_correlation(Some(""), Some("ctx"), Some("mid"));
        assert!(!m.contains_key("taskId"));
        assert_eq!(m.get("contextId"), Some(&json!("ctx")));
        assert_eq!(m.get("messageId"), Some(&json!("mid")));
    }

    #[test]
    fn extra_kv_skips_null() {
        assert!(extra_kv("k", None).is_empty());
        assert!(extra_kv("k", Some(Value::Null)).is_empty());
        let m = extra_kv("k", Some(json!(1)));
        assert_eq!(m.get("k"), Some(&json!(1)));
    }

    #[test]
    fn span_elapsed_advances() {
        let mut span = client_span("agent-x");
        thread::sleep(Duration::from_millis(5));
        assert!(span.elapsed_since_start_ms() >= 1);
        // mark/complete exercise the log path without panicking
        span.mark("invoke_start");
        thread::sleep(Duration::from_millis(2));
        let mut extra = BTreeMap::new();
        extra.insert("streaming".to_string(), json!(false));
        span.complete_with("invoke_complete", &extra);
    }

    #[test]
    fn server_span_subject_is_task() {
        let mut span = server_span("task-1");
        span.mark_with("handler_first_chunk", &message_correlation(Some("task-1"), None, None));
        span.complete("handler_stream_complete");
    }
}
