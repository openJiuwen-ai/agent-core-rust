//! 信息中心能力面（Java `InformationCapability` + 嵌套 `QuerySignalCapability`）。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::event_capability::EventCapability;

/// 信息中心的能力声明：可订阅的事件类型 + 可查询的信号面
/// （Java `InformationCapability` record）。
///
/// Java 紧凑构造器把 null 集合规整为空集合并做防御拷贝；Rust 值语义下
/// 防御拷贝天然成立（`HashMap` move 进 struct），构造方只需直接传入。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InformationCapability {
    #[serde(default)]
    event_capabilities: HashMap<String, EventCapability>,
    #[serde(default)]
    query_signals: HashMap<String, QuerySignalCapability>,
}

impl InformationCapability {
    pub fn new(
        event_capabilities: HashMap<String, EventCapability>,
        query_signals: HashMap<String, QuerySignalCapability>,
    ) -> Self {
        Self {
            event_capabilities,
            query_signals,
        }
    }

    /// 可订阅的事件类型集合（Java `subscriptionEventTypes()` = keySet）。
    pub fn subscription_event_types(&self) -> impl Iterator<Item = &str> {
        self.event_capabilities.keys().map(|s| s.as_str())
    }

    pub fn event_capabilities(&self) -> &HashMap<String, EventCapability> {
        &self.event_capabilities
    }

    pub fn query_signals(&self) -> &HashMap<String, QuerySignalCapability> {
        &self.query_signals
    }
}

/// 可查询信号的能力声明（Java 嵌套 record `QuerySignalCapability`）。
///
/// 校验：`uri` 非空非 blank；`minimum_poll_interval_ms >= 0`；
/// `recommended_poll_interval_ms >= minimum_poll_interval_ms`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuerySignalCapability {
    uri: String,
    minimum_poll_interval_ms: i64,
    recommended_poll_interval_ms: i64,
}

impl QuerySignalCapability {
    pub fn new(
        uri: &str,
        minimum_poll_interval_ms: i64,
        recommended_poll_interval_ms: i64,
    ) -> Result<Self, AwarenessError> {
        if uri.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "uri must be non-blank".into(),
            ));
        }
        if minimum_poll_interval_ms < 0 {
            return Err(AwarenessError::InvalidContract(
                "minimumPollIntervalMs must be >= 0".into(),
            ));
        }
        if recommended_poll_interval_ms < minimum_poll_interval_ms {
            return Err(AwarenessError::InvalidContract(
                "recommendedPollIntervalMs must be >= minimumPollIntervalMs".into(),
            ));
        }
        Ok(Self {
            uri: uri.to_owned(),
            minimum_poll_interval_ms,
            recommended_poll_interval_ms,
        })
    }

    pub fn uri(&self) -> &str {
        &self.uri
    }

    pub fn minimum_poll_interval_ms(&self) -> i64 {
        self.minimum_poll_interval_ms
    }

    pub fn recommended_poll_interval_ms(&self) -> i64 {
        self.recommended_poll_interval_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::information::event_capability::{
        json_val, EventCapability, EventSemanticKind,
    };

    fn entered() -> EventCapability {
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
    fn exposes_typed_event_capability() {
        let mut events = HashMap::new();
        let cap = entered();
        events.insert("driver.entered".to_owned(), cap);
        let info = InformationCapability::new(events, HashMap::new());
        let got = info
            .event_capabilities()
            .get("driver.entered")
            .expect("present");
        assert_eq!(got.kind(), EventSemanticKind::StateTransition);
        assert_eq!(got.state_key(), Some("cabin.occupancy"));
        assert_eq!(
            got.state_signal_value(),
            Some(&serde_json::Value::Bool(true))
        );
        assert!(info
            .subscription_event_types()
            .any(|t| t == "driver.entered"));
    }

    #[test]
    fn empty_collections_behave_like_java_null_to_empty() {
        // Java: new InformationCapability(null, null)
        let info = InformationCapability::new(HashMap::new(), HashMap::new());
        assert_eq!(info.subscription_event_types().count(), 0);
        assert!(info.query_signals().is_empty());
    }

    #[test]
    fn value_semantics_isolates_caller_maps() {
        // Java: collectionsAreImmutableCopies —— 修改构造入参不影响内部集合。
        let mut events = HashMap::new();
        events.insert("driver.entered".to_owned(), entered());
        let info = InformationCapability::new(events, HashMap::new());
        // （Rust 值语义下 events 已 move；用克隆路径再验一次隔离。）
        let mut cloned = info.event_capabilities().clone();
        cloned.insert("driver.left".to_owned(), entered());
        assert!(info.subscription_event_types().all(|t| t != "driver.left"));
    }

    #[test]
    fn query_signal_capability_validates() {
        assert!(QuerySignalCapability::new("car://Vehicle/Body/Speed", 1000, 5000).is_ok());
        assert!(QuerySignalCapability::new("", 1000, 5000).is_err());
        assert!(QuerySignalCapability::new("uri", -1, 5000).is_err());
        assert!(QuerySignalCapability::new("uri", 5000, 1000).is_err());
    }
}
