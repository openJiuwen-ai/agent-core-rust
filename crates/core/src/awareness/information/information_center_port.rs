//! 信息中心端口（Java `InformationCenterPort` interface）。
//!
//! awareness 包内的**零消费方**端口：它面向宿主（JNI 第二刀时由宿主注入
//! 实现），trigger 运行时的事件入口是 `CallbackEventSource::on_event`
//! （携带 `InformationEvent`），不经此端口。保持 Java 的同步签名。
//!
//! 能力面（capabilities）/ 查询（query）/ 订阅（subscribe / unsubscribe）。

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::information_capability::InformationCapability;
use crate::awareness::information::query::{QueryRequest, QueryResult};
use crate::awareness::information::subscription::{SubscriptionHandle, SubscriptionRequest};

/// 信息中心端口——感知数据的上游抽象（Java `InformationCenterPort`）。
pub trait InformationCenterPort {
    /// 声明本中心可订阅的事件类型与可查询的信号面。
    fn capabilities(&self) -> InformationCapability;

    /// 查询一批信号的当前值。
    fn query(&self, request: QueryRequest) -> Result<QueryResult, AwarenessError>;

    /// 订阅事件；返回句柄。
    fn subscribe(&self, request: SubscriptionRequest)
        -> Result<SubscriptionHandle, AwarenessError>;

    /// 按句柄 id 退订。
    fn unsubscribe(&self, subscription_id: &str) -> Result<(), AwarenessError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use std::collections::{HashMap, HashSet};

    /// Java `informationCenterPortCompilesWithFakeImpl` 的对齐：
    /// 匿名实现 → Rust 闭包式 struct，四个方法全部可达。
    struct FakeCenter;

    impl InformationCenterPort for FakeCenter {
        fn capabilities(&self) -> InformationCapability {
            let entered = crate::awareness::information::event_capability::EventCapability::new(
                "driver.entered",
                crate::awareness::information::event_capability::EventSemanticKind::StateTransition,
                Some("cabin.occupancy".into()),
                Some("present".into()),
                Some("car://Vehicle/Cabin/Seat/DetectStatus/Row1/Pos1".into()),
                Some(true.into()),
                None,
            )
            .expect("valid capability");
            let mut events = HashMap::new();
            events.insert("driver.entered".to_owned(), entered);
            let mut signals = HashMap::new();
            signals.insert(
                "car://Vehicle/Body/Speed".to_owned(),
                crate::awareness::information::information_capability::QuerySignalCapability::new(
                    "car://Vehicle/Body/Speed",
                    1000,
                    5000,
                )
                .expect("valid signal"),
            );
            InformationCapability::new(events, signals)
        }

        fn query(&self, request: QueryRequest) -> Result<QueryResult, AwarenessError> {
            Ok(QueryResult::new(
                request.request_id().map(str::to_owned),
                HashMap::new(),
                HashMap::new(),
                Utc.timestamp_opt(0, 0).unwrap(),
            ))
        }

        fn subscribe(
            &self,
            request: SubscriptionRequest,
        ) -> Result<SubscriptionHandle, AwarenessError> {
            SubscriptionHandle::new(
                "sub-1",
                request.consumer_id(),
                request
                    .event_types()
                    .map(str::to_owned)
                    .collect::<HashSet<_>>(),
                Utc.timestamp_opt(0, 0).unwrap(),
            )
        }

        fn unsubscribe(&self, _subscription_id: &str) -> Result<(), AwarenessError> {
            Ok(())
        }
    }

    #[test]
    fn port_compiles_with_fake_impl() {
        use chrono::TimeZone;

        let port = FakeCenter;
        let cap = port.capabilities();
        assert!(cap
            .subscription_event_types()
            .any(|t| t == "driver.entered"));
        assert!(cap.query_signals().contains_key("car://Vehicle/Body/Speed"));

        let request = QueryRequest::new(
            Some("req-1".into()),
            "dev-1",
            vec!["car://Vehicle/Body/Speed".to_owned()],
        )
        .expect("valid request");
        let result = port.query(request).expect("query ok");
        assert!(result.observed_at() == &Utc.timestamp_opt(0, 0).unwrap());

        let mut types = HashSet::new();
        types.insert("driver.entered".to_owned());
        let request =
            SubscriptionRequest::new("consumer-1", types, "http://localhost:8081/callback")
                .expect("valid subscription");
        let handle = port.subscribe(request).expect("subscribe ok");
        assert_eq!(handle.subscription_id(), "sub-1");

        assert!(port.unsubscribe("sub-1").is_ok());
    }
}
