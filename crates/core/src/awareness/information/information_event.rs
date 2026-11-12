//! 信息事件（Java `InformationEvent` record）——事件进入 trigger 运行时的载体。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;

/// 一条感知事件（Java `InformationEvent`）。
///
/// 紧凑构造器校验：`event_id` / `event_type` / `device_id` 非空非 blank
/// （Java 侧 `null` → NPE、`""` → IllegalArgumentException；Rust 入参为
/// 非 Option `&str`，null 用例由空串承担同一「必填非空」语义）；
/// `occurred_at` 必填；`attributes` 允许缺省（空集）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InformationEvent {
    event_id: String,
    event_type: String,
    device_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    old_value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_value: Option<serde_json::Value>,
    occurred_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_version: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    attributes: HashMap<String, serde_json::Value>,
}

impl InformationEvent {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        event_id: &str,
        event_type: &str,
        device_id: &str,
        subject: Option<String>,
        old_value: Option<serde_json::Value>,
        new_value: Option<serde_json::Value>,
        occurred_at: DateTime<Utc>,
        source_version: Option<String>,
        attributes: HashMap<String, serde_json::Value>,
    ) -> Result<Self, AwarenessError> {
        if event_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "eventId must be non-blank".into(),
            ));
        }
        if event_type.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "eventType must be non-blank".into(),
            ));
        }
        if device_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "deviceId must be non-blank".into(),
            ));
        }
        Ok(Self {
            event_id: event_id.to_owned(),
            event_type: event_type.to_owned(),
            device_id: device_id.to_owned(),
            subject,
            old_value,
            new_value,
            occurred_at,
            source_version,
            attributes,
        })
    }

    pub fn event_id(&self) -> &str {
        &self.event_id
    }

    pub fn event_type(&self) -> &str {
        &self.event_type
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    pub fn old_value(&self) -> Option<&serde_json::Value> {
        self.old_value.as_ref()
    }

    pub fn new_value(&self) -> Option<&serde_json::Value> {
        self.new_value.as_ref()
    }

    pub fn occurred_at(&self) -> &DateTime<Utc> {
        &self.occurred_at
    }

    pub fn source_version(&self) -> Option<&str> {
        self.source_version.as_deref()
    }

    pub fn attributes(&self) -> &HashMap<String, serde_json::Value> {
        &self.attributes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.timestamp_opt(1_700_000_000, 0).unwrap()
    }

    #[test]
    fn blank_core_fields_are_rejected() {
        // Java: requiresNonBlankCoreFields —— null 与 "" 两类用例在 Rust 侧
        // 由空串 / 空白串承担（必填非空同语义）。
        assert!(InformationEvent::new(
            "",
            "type",
            "dev",
            None,
            None,
            None,
            now(),
            None,
            HashMap::new()
        )
        .is_err());
        assert!(InformationEvent::new(
            "id",
            "",
            "dev",
            None,
            None,
            None,
            now(),
            None,
            HashMap::new()
        )
        .is_err());
        assert!(InformationEvent::new(
            "id",
            "type",
            "",
            None,
            None,
            None,
            now(),
            None,
            HashMap::new()
        )
        .is_err());
        assert!(InformationEvent::new(
            "id",
            "type",
            "  ",
            None,
            None,
            None,
            now(),
            None,
            HashMap::new()
        )
        .is_err());
    }

    #[test]
    fn missing_attributes_behave_like_java_null_to_empty() {
        // Java: attributesNullBecomesEmptyImmutable
        let ev = InformationEvent::new(
            "id",
            "type",
            "dev",
            None,
            Some(false.into()),
            Some(true.into()),
            now(),
            None,
            HashMap::new(),
        )
        .expect("valid event");
        assert!(ev.attributes().is_empty());
    }

    #[test]
    fn value_semantics_isolates_caller_attributes() {
        // Java: attributesAreCopied —— 构造后修改入参 map 不影响事件内部副本。
        let mut attrs = HashMap::new();
        attrs.insert("key".to_owned(), serde_json::Value::String("value".into()));
        let ev = InformationEvent::new(
            "id",
            "type",
            "dev",
            None,
            None,
            None,
            now(),
            None,
            attrs.clone(),
        )
        .expect("valid event");
        attrs.insert("extra".to_owned(), "leaked".into());
        assert!(!ev.attributes().contains_key("extra"));
        assert_eq!(
            ev.attributes().get("key"),
            Some(&serde_json::Value::String("value".into()))
        );
    }
}
