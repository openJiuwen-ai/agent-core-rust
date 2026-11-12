//! 驾驶周期服务（Java `DrivingCycleService` + `InMemoryDrivingCycleService`）。

use std::collections::HashMap;
use std::sync::Mutex;

use crate::awareness::information::InformationEvent;

/// 驾驶周期跟踪（Java `DrivingCycleService` 接口）。
///
/// 驾驶周期自 `driver.entered` 开始、`driver.left` 结束；开周期内到达的
/// 事件（`driving.started` / `driving.stopped` / 重复的 `driver.entered`）
/// 归属当前周期。
///
/// [`DrivingCycleService::on_event`] 返回该事件所属的周期 id：
/// - `driver.entered`：刚开启的周期 id；已有周期在开时返回既有 id
///   （对漏掉 `driver.left` 的防御）；
/// - `driver.left`：刚关闭的周期 id；无开周期时返回 `None`；
/// - 其他事件：当前开周期 id，无则 `None`。
///
/// 返回值由触发器 store 消费，作为声明 `once_per_driving_cycle = true`
/// 的任务做幂等 run 的键；`None` 告知 store 回退到逐事件幂等。
pub trait DrivingCycleService: Send + Sync {
    fn on_event(&self, event: &InformationEvent) -> Option<String>;
}

/// 内存实现：按设备跟踪驾驶周期（Java `InMemoryDrivingCycleService`）。
///
/// 状态在进程重启后丢失——与驾驶周期及感知层的瞬态性质一致（感知层的
/// 信号边沿状态同样只在内存）。触发器 store 在持有自身监视器的情况下
/// 调用 [`DrivingCycleService::on_event`]；本实现的锁独立，不构成死锁环
/// （Java javadoc 同语义）。
#[derive(Debug, Default)]
pub struct InMemoryDrivingCycleService {
    device_to_cycle_id: Mutex<HashMap<String, String>>,
}

impl InMemoryDrivingCycleService {
    pub fn new() -> Self {
        Self::default()
    }
}

const DRIVER_ENTERED: &str = "driver.entered";
const DRIVER_LEFT: &str = "driver.left";

impl DrivingCycleService for InMemoryDrivingCycleService {
    fn on_event(&self, event: &InformationEvent) -> Option<String> {
        let mut device_to_cycle_id = self
            .device_to_cycle_id
            .lock()
            .expect("driving cycle map lock");
        let device_id = event.device_id();
        match event.event_type() {
            DRIVER_ENTERED => {
                if let Some(current) = device_to_cycle_id.get(device_id) {
                    return Some(current.clone());
                }
                let new_cycle_id = generate_cycle_id(device_id);
                device_to_cycle_id.insert(device_id.to_owned(), new_cycle_id.clone());
                Some(new_cycle_id)
            }
            DRIVER_LEFT => device_to_cycle_id.remove(device_id),
            _ => device_to_cycle_id.get(device_id).cloned(),
        }
    }
}

/// Java `generateCycleId`：`"cycle-{deviceId}-" + UUID.randomUUID()`。
fn generate_cycle_id(device_id: &str) -> String {
    format!("cycle-{device_id}-{}", uuid::Uuid::new_v4())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    const DEVICE_A: &str = "device-A";
    const DEVICE_B: &str = "device-B";

    fn instant(s: &str) -> DateTime<Utc> {
        s.parse().expect("valid instant")
    }

    fn event(event_id: &str, event_type: &str, device_id: &str) -> InformationEvent {
        InformationEvent::new(
            event_id,
            event_type,
            device_id,
            None,
            None,
            None,
            instant("2026-08-31T12:00:00Z"),
            None,
            HashMap::new(),
        )
        .expect("valid information event")
    }

    #[test]
    fn driver_entered_opens_new_cycle() {
        let service = InMemoryDrivingCycleService::new();
        let cycle_id = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        assert!(cycle_id.is_some());
        assert!(cycle_id
            .expect("cycle id")
            .starts_with(&format!("cycle-{DEVICE_A}-")));
    }

    #[test]
    fn second_driver_entered_without_left_returns_same_cycle_id() {
        let service = InMemoryDrivingCycleService::new();
        let first = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        let second = service.on_event(&event("e2", "driver.entered", DEVICE_A));
        assert_eq!(second, first);
    }

    #[test]
    fn driver_left_returns_just_closed_cycle_id() {
        let service = InMemoryDrivingCycleService::new();
        let opened = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        let closed = service.on_event(&event("e2", "driver.left", DEVICE_A));
        assert_eq!(closed, opened);
    }

    #[test]
    fn driver_left_without_open_cycle_returns_none() {
        let service = InMemoryDrivingCycleService::new();
        let closed = service.on_event(&event("e1", "driver.left", DEVICE_A));
        assert_eq!(closed, None);
    }

    #[test]
    fn second_driver_left_after_close_returns_none() {
        let service = InMemoryDrivingCycleService::new();
        service.on_event(&event("e1", "driver.entered", DEVICE_A));
        service.on_event(&event("e2", "driver.left", DEVICE_A));
        let second_close = service.on_event(&event("e3", "driver.left", DEVICE_A));
        assert_eq!(second_close, None);
    }

    #[test]
    fn driving_started_within_open_cycle_returns_current_cycle_id() {
        let service = InMemoryDrivingCycleService::new();
        let opened = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        let from_started = service.on_event(&event("e2", "driving.started", DEVICE_A));
        assert_eq!(from_started, opened);
    }

    #[test]
    fn driving_stopped_within_open_cycle_returns_current_cycle_id() {
        let service = InMemoryDrivingCycleService::new();
        let opened = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        let from_stopped = service.on_event(&event("e2", "driving.stopped", DEVICE_A));
        assert_eq!(from_stopped, opened);
    }

    #[test]
    fn driving_started_without_open_cycle_returns_none() {
        let service = InMemoryDrivingCycleService::new();
        let from_started = service.on_event(&event("e1", "driving.started", DEVICE_A));
        assert_eq!(from_started, None);
    }

    #[test]
    fn other_event_type_without_open_cycle_returns_none() {
        let service = InMemoryDrivingCycleService::new();
        let result = service.on_event(&event("e1", "vehicle.ignition", DEVICE_A));
        assert_eq!(result, None);
    }

    #[test]
    fn cycles_are_tracked_per_device() {
        let service = InMemoryDrivingCycleService::new();
        let cycle_a = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        let cycle_b = service.on_event(&event("e2", "driver.entered", DEVICE_B));
        assert_ne!(cycle_a, cycle_b);
        assert_eq!(
            service.on_event(&event("e3", "driving.started", DEVICE_A)),
            cycle_a
        );
        assert_eq!(
            service.on_event(&event("e4", "driving.started", DEVICE_B)),
            cycle_b
        );
    }

    #[test]
    fn full_cycle_produces_distinct_ids_across_enter_events() {
        let service = InMemoryDrivingCycleService::new();
        let cycle1 = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        service.on_event(&event("e2", "driver.left", DEVICE_A));
        let cycle2 = service.on_event(&event("e3", "driver.entered", DEVICE_A));
        assert_ne!(cycle2, cycle1);
    }

    #[test]
    fn driver_left_within_cycle_does_not_affect_other_devices() {
        let service = InMemoryDrivingCycleService::new();
        let cycle_a = service.on_event(&event("e1", "driver.entered", DEVICE_A));
        let cycle_b = service.on_event(&event("e2", "driver.entered", DEVICE_B));

        service.on_event(&event("e3", "driver.left", DEVICE_A));
        assert_eq!(
            service.on_event(&event("e4", "driving.started", DEVICE_B)),
            cycle_b
        );
        assert_eq!(
            service.on_event(&event("e5", "driving.started", DEVICE_A)),
            None
        );
        assert!(cycle_a.is_some());
    }
}
