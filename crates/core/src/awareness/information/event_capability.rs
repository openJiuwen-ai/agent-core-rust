//! 事件能力与语义种类（Java `EventCapability` + `EventSemanticKind`）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;

/// 事件语义种类（Java `EventSemanticKind`）。
///
/// wire 名保持 Java enum 名（`STATE_TRANSITION` / `OCCURRENCE`），
/// 便于跨侧诊断信息对齐。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventSemanticKind {
    /// 状态迁移事件：信号从旧值变到新值（携带 state key/value 守卫）。
    StateTransition,
    /// 发生型事件：某事在时间窗内发生过（携带 occurrence window）。
    Occurrence,
}

/// 单类事件的能力声明（Java `EventCapability` record）。
///
/// 紧凑构造器校验逐条对齐：
/// - `eventType` 非空非 blank、`kind` 必填；
/// - `STATE_TRANSITION`：`state_key` / `state_value` 必填；
///   `state_signal_uri` 与 `state_signal_value` 同缺同备；
///   `occurrence_window_ms` 必须缺省；
/// - `OCCURRENCE`：state 四字段必须全缺省；`occurrence_window_ms`
///   ∈ (0, 24h]（毫秒，24h = 86_400_000）；
/// - `state_value` / `state_signal_value` 必须是标量
///   （null / string / bool / number）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventCapability {
    event_type: String,
    kind: EventSemanticKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state_value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state_signal_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state_signal_value: Option<serde_json::Value>,
    /// 发生窗（毫秒）；OCCURRENCE 必填且 ∈ (0, 24h]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    occurrence_window_ms: Option<i64>,
}

/// 24 小时换算毫秒（Java `Duration.ofHours(24)` 上界）。
const MAX_OCCURRENCE_WINDOW_MS: i64 = 86_400_000;

impl EventCapability {
    /// 校验构造（Java 紧凑构造器的 `IllegalArgumentException` → `Err`）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        event_type: &str,
        kind: EventSemanticKind,
        state_key: Option<String>,
        state_value: Option<serde_json::Value>,
        state_signal_uri: Option<String>,
        state_signal_value: Option<serde_json::Value>,
        occurrence_window_ms: Option<i64>,
    ) -> Result<Self, AwarenessError> {
        if event_type.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "eventType and kind are required".into(),
            ));
        }
        let state = matches!(kind, EventSemanticKind::StateTransition);
        if state {
            let bad_key = state_key.as_deref().map_or(true, |s| s.trim().is_empty());
            if bad_key
                || state_value.is_none()
                || state_signal_uri.is_none() != state_signal_value.is_none()
                || occurrence_window_ms.is_some()
            {
                return Err(AwarenessError::InvalidContract(
                    "state event has invalid semantic fields".into(),
                ));
            }
        } else if state_key.is_some()
            || state_value.is_some()
            || state_signal_uri.is_some()
            || state_signal_value.is_some()
            || occurrence_window_ms.is_none()
            || occurrence_window_ms.is_some_and(|ms| ms <= 0 || ms > MAX_OCCURRENCE_WINDOW_MS)
        {
            return Err(AwarenessError::InvalidContract(
                "occurrence event requires a window in (0,24h]".into(),
            ));
        }
        if !scalar(&state_value) || !scalar(&state_signal_value) {
            return Err(AwarenessError::InvalidContract(
                "state values must be scalar".into(),
            ));
        }
        Ok(Self {
            event_type: event_type.to_owned(),
            kind,
            state_key,
            state_value,
            state_signal_uri,
            state_signal_value,
            occurrence_window_ms,
        })
    }

    pub fn event_type(&self) -> &str {
        &self.event_type
    }

    pub fn kind(&self) -> EventSemanticKind {
        self.kind
    }

    pub fn state_key(&self) -> Option<&str> {
        self.state_key.as_deref()
    }

    pub fn state_value(&self) -> Option<&serde_json::Value> {
        self.state_value.as_ref()
    }

    pub fn state_signal_uri(&self) -> Option<&str> {
        self.state_signal_uri.as_deref()
    }

    pub fn state_signal_value(&self) -> Option<&serde_json::Value> {
        self.state_signal_value.as_ref()
    }

    pub fn occurrence_window_ms(&self) -> Option<i64> {
        self.occurrence_window_ms
    }
}

/// Java `scalar(Object)`：null / String / Boolean / Number。
fn scalar(value: &Option<serde_json::Value>) -> bool {
    value
        .as_ref()
        .map_or(true, |v| v.is_string() || v.is_boolean() || v.is_number())
}

/// serde_json::Value 在测试里的便捷构造（对标 Java 字面量装箱）。
#[cfg(test)]
pub(crate) fn json_val(v: impl Into<serde_json::Value>) -> Option<serde_json::Value> {
    Some(v.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_transition() -> EventCapability {
        EventCapability::new(
            "driver.entered",
            EventSemanticKind::StateTransition,
            Some("cabin.occupancy".into()),
            json_val("present"),
            Some("car://Vehicle/Cabin/Seat/DetectStatus/Row1/Pos1".into()),
            json_val(true),
            None,
        )
        .expect("valid state capability")
    }

    #[test]
    fn state_transition_capability_passes_validation() {
        let cap = state_transition();
        assert_eq!(cap.event_type(), "driver.entered");
        assert_eq!(cap.kind(), EventSemanticKind::StateTransition);
        assert_eq!(cap.state_key(), Some("cabin.occupancy"));
        assert_eq!(
            cap.state_signal_value(),
            Some(&serde_json::Value::Bool(true))
        );
    }

    #[test]
    fn blank_event_type_is_rejected() {
        assert!(EventCapability::new(
            "  ",
            EventSemanticKind::StateTransition,
            Some("k".into()),
            json_val("v"),
            None,
            None,
            None
        )
        .is_err());
    }

    #[test]
    fn occurrence_with_zero_window_is_rejected() {
        // Java: new EventCapability("navigation.arrived", OCCURRENCE, null,null,null,null, Duration.ZERO)
        assert!(EventCapability::new(
            "navigation.arrived",
            EventSemanticKind::Occurrence,
            None,
            None,
            None,
            None,
            Some(0)
        )
        .is_err());
    }

    #[test]
    fn occurrence_window_bounds() {
        let build = |ms: Option<i64>| {
            EventCapability::new(
                "navigation.arrived",
                EventSemanticKind::Occurrence,
                None,
                None,
                None,
                None,
                ms,
            )
        };
        assert!(build(None).is_err());
        assert!(build(Some(-1)).is_err());
        assert!(build(Some(1)).is_ok());
        assert!(build(Some(MAX_OCCURRENCE_WINDOW_MS)).is_ok());
        assert!(build(Some(MAX_OCCURRENCE_WINDOW_MS + 1)).is_err());
    }

    #[test]
    fn signal_uri_and_value_must_pair_up() {
        assert!(EventCapability::new(
            "driver.entered",
            EventSemanticKind::StateTransition,
            Some("k".into()),
            json_val("v"),
            Some("car://sig".into()),
            None,
            None
        )
        .is_err());
    }

    #[test]
    fn non_scalar_state_value_is_rejected() {
        assert!(EventCapability::new(
            "driver.entered",
            EventSemanticKind::StateTransition,
            Some("k".into()),
            Some(serde_json::json!({"nested": 1})),
            None,
            None,
            None
        )
        .is_err());
    }
}
