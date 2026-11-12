//! 事件记录（Java `TriggerEvent` / `TriggerDeliveryEvent`）。
//!
//! `TriggerEvent` 是事件源进入物化管线的载体（无构造校验，`payload`
//! 允许缺省——Java null → `Map.of()`）；`TriggerDeliveryEvent` 是
//! owner/device 事件流的持久化投递记录（`eventId` 为 store 生成的、
//! 按 owner/device 单调递增的序列号，支撑浏览器流的 `Last-Event-ID`
//! 重放——携带关联标识与 opaque payload，不携带完整 Run 快照，使投递
//! 流与 Run 生命周期解耦，Java javadoc 原语义）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 触发器事件（Java `TriggerEvent` record；无构造校验）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerEvent {
    event_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_instance_id: Option<String>,
    owner_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deduplication_key: Option<String>,
    occurred_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    payload: HashMap<String, serde_json::Value>,
}

impl TriggerEvent {
    pub fn new(
        event_id: &str,
        source_instance_id: Option<String>,
        owner_id: &str,
        deduplication_key: Option<String>,
        occurred_at: DateTime<Utc>,
        payload: HashMap<String, serde_json::Value>,
    ) -> Self {
        Self {
            event_id: event_id.to_owned(),
            source_instance_id,
            owner_id: owner_id.to_owned(),
            deduplication_key,
            occurred_at,
            payload,
        }
    }

    pub fn event_id(&self) -> &str {
        &self.event_id
    }

    pub fn source_instance_id(&self) -> Option<&str> {
        self.source_instance_id.as_deref()
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn deduplication_key(&self) -> Option<&str> {
        self.deduplication_key.as_deref()
    }

    pub fn occurred_at(&self) -> &DateTime<Utc> {
        &self.occurred_at
    }

    pub fn payload(&self) -> &HashMap<String, serde_json::Value> {
        &self.payload
    }
}

/// 投递记录（Java `TriggerDeliveryEvent` record；无构造校验）。
///
/// 不可变、`event_id` 单调递增，由运行时在 Run 状态迁移完成后追加。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerDeliveryEvent {
    event_id: i64,
    owner_id: String,
    device_id: String,
    trigger_id: String,
    run_id: String,
    r#type: String,
    payload: String,
    occurred_at: DateTime<Utc>,
}

impl TriggerDeliveryEvent {
    pub fn new(
        event_id: i64,
        owner_id: &str,
        device_id: &str,
        trigger_id: &str,
        run_id: &str,
        type_: &str,
        payload: &str,
        occurred_at: DateTime<Utc>,
    ) -> Self {
        Self {
            event_id,
            owner_id: owner_id.to_owned(),
            device_id: device_id.to_owned(),
            trigger_id: trigger_id.to_owned(),
            run_id: run_id.to_owned(),
            r#type: type_.to_owned(),
            payload: payload.to_owned(),
            occurred_at,
        }
    }

    pub fn event_id(&self) -> i64 {
        self.event_id
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn trigger_id(&self) -> &str {
        &self.trigger_id
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Java accessor `type()`（`type` 是 Rust 关键字，字段保留原始名）。
    pub fn type_(&self) -> &str {
        &self.r#type
    }

    pub fn payload(&self) -> &str {
        &self.payload
    }

    pub fn occurred_at(&self) -> &DateTime<Utc> {
        &self.occurred_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
    }

    #[test]
    fn trigger_event_keeps_fields_and_defaults_payload() {
        let mut payload = HashMap::new();
        payload.insert("speed".to_owned(), serde_json::Value::from(42));
        let ev = TriggerEvent::new(
            "evt-1",
            Some("src-1".into()),
            "owner-1",
            Some("dedup-1".into()),
            at(),
            payload.clone(),
        );
        assert_eq!(ev.event_id(), "evt-1");
        assert_eq!(ev.source_instance_id(), Some("src-1"));
        assert_eq!(ev.owner_id(), "owner-1");
        assert_eq!(ev.deduplication_key(), Some("dedup-1"));
        assert_eq!(ev.occurred_at(), &at());
        assert_eq!(ev.payload(), &payload);

        // Java null payload → Map.of()：serde 缺省 → 空集。
        let json = serde_json::json!({
            "eventId": "evt-2",
            "ownerId": "owner-1",
            "occurredAt": "2026-08-20T10:00:00Z"
        });
        let back: TriggerEvent = serde_json::from_value(json).expect("deserialize");
        assert!(back.payload().is_empty());
        assert_eq!(back.source_instance_id(), None);
        assert_eq!(back.deduplication_key(), None);
    }

    #[test]
    fn trigger_event_round_trips_through_camel_case_json() {
        let ev = TriggerEvent::new("evt-1", None, "owner-1", None, at(), HashMap::new());
        let json = serde_json::to_value(&ev).expect("serialize");
        assert_eq!(json.get("eventId").and_then(|v| v.as_str()), Some("evt-1"));
        assert_eq!(
            json.get("occurredAt").and_then(|v| v.as_str()),
            Some("2026-08-20T10:00:00Z")
        );
        let back: TriggerEvent = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, ev);
    }

    #[test]
    fn delivery_event_keeps_fields_and_serializes_type() {
        // Java TriggerDeliveryEvent 无独立测试文件；字段保留 + wire 形状
        // （type 键名不被 rename 破坏）为 store（T11）读取路径的前置冒烟。
        let ev = TriggerDeliveryEvent::new(
            7,
            "owner-1",
            "car-1",
            "trigger-1",
            "run-1",
            "run.succeeded",
            "{\"ok\":true}",
            at(),
        );
        assert_eq!(ev.event_id(), 7);
        assert_eq!(ev.owner_id(), "owner-1");
        assert_eq!(ev.device_id(), "car-1");
        assert_eq!(ev.trigger_id(), "trigger-1");
        assert_eq!(ev.run_id(), "run-1");
        assert_eq!(ev.type_(), "run.succeeded");
        assert_eq!(ev.payload(), "{\"ok\":true}");
        assert_eq!(ev.occurred_at(), &at());

        let json = serde_json::to_value(&ev).expect("serialize");
        assert_eq!(json.get("eventId").and_then(|v| v.as_i64()), Some(7));
        assert_eq!(
            json.get("type").and_then(|v| v.as_str()),
            Some("run.succeeded")
        );
        let back: TriggerDeliveryEvent = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, ev);
    }
}
