//! 驾驶周期与边沿状态（Java `com.openjiuwen.core.awareness.trigger.cycle` 包）。
//!
//! Java 包 6 文件收敛为 3 个概念文件（trait + InMemory 实现成对）：
//! - [`driving_cycle`]：`DrivingCycleService` + 内存实现——驾驶周期
//!   「每周期一次」幂等键的来源（`driver.entered` 开周期、`driver.left`
//!   关周期）
//! - [`signal_edge`]：`SignalEdgeState` + 内存实现——单信号阈值条件的
//!   EDGE / PERIODIC 边沿语义（信号层协作者只看布尔 `currently_true`）
//! - [`aggregate_edge`]：`AggregateEdgeState` + 内存实现——整表达式
//!   （AllOf）的边沿 / 持续 / 冷却状态机（聚合层协作者消费无状态求值器
//!   发出的三值 `Truth`）
//!
//! Java 的方法级 `synchronized` → `Mutex`（实现内部可变、单锁原子化
//! 每次 `should_fire`）；接口契约「实现必须对触发器 store 的并发访问
//! 安全」以 `Send + Sync` 上界表达（仓内并发 port 的通行形态）。瞬态
//! 状态不持久化——重启即全部重臂，与感知层的瞬态性质一致。
//!
//! FALSE / UNKNOWN 重臂语义（Java javadoc 照搬）：两者清除上升沿基线
//! 与已触发标志，但**不清除** `last_fired_at`——缺失/过期事实重臂边沿，
//! 却不让条件逃脱最近一次触发所约束的冷却节流。

mod aggregate_edge;
mod driving_cycle;
mod signal_edge;

pub use aggregate_edge::{AggregateEdgeState, InMemoryAggregateEdgeState};
pub use driving_cycle::{DrivingCycleService, InMemoryDrivingCycleService};
pub use signal_edge::{InMemorySignalEdgeState, SignalEdgeState};
