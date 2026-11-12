//! 信息中心端口与事件/查询/订阅契约——Java `com.openjiuwen.core.awareness.
//! information` 包的 Rust 对应（9 个 record/interface 合并为 6 个文件）。
//!
//! 这是 awareness 的**感知数据上游抽象**：`InformationCenterPort` 由宿主实现
//! （capabilities / query / subscribe / unsubscribe）；`InformationEvent` 是
//! 事件进入 trigger 运行时的载体（`CallbackEventSource::on_event` 的入参）。
//!
//! 所有类型照搬 Java record 的紧凑构造器校验：构造走 `new(...) ->
//! Result<Self, AwarenessError>`，字段私有 + 访问器方法，保证实例必经校验
//! （serde 反序列化路径的校验对齐随 sqlite codec 批次处理，见 change T10）。
//!
//! 类型映射口径：`Object` 标量/自由值 → `serde_json::Value`；`Instant` →
//! `chrono::DateTime<Utc>`；`Duration` 窗口/轮询间隔 → 毫秒 `i64`；
//! 字段 `rename_all = "camelCase"` 对齐 Java record accessor（design D5）。

mod event_capability;
mod information_capability;
mod information_center_port;
mod information_event;
mod query;
mod subscription;

pub use event_capability::{EventCapability, EventSemanticKind};
pub use information_capability::{InformationCapability, QuerySignalCapability};
pub use information_center_port::InformationCenterPort;
pub use information_event::InformationEvent;
pub use query::{QueryRequest, QueryResult};
pub use subscription::{SubscriptionHandle, SubscriptionRequest};
