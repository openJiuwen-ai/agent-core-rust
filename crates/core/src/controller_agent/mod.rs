//! `controller_agent` 模块根：`controller`（第 3 层）的 `BaseAgent` 适配器。
//!
//! 2026-11-01 从 `single_agent` 独立出来（方案 C03），与 `single_agent` 的 ReAct
//! 实现无共享；门面路径 `agents::ControllerAgent` 不变。
//!
//! `self::` 必需——2018 edition 的 `use` 裸路径按外部 crate 解析。

pub mod controller_agent;
pub use self::controller_agent::ControllerAgent;
