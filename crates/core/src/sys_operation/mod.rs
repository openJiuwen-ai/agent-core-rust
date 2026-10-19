//! `sys_operation` — 系统操作卡片与本地执行运行时（第 1 层）。
//!
//! 上游 `com.openjiuwen.core.foundation.sys_operation`。三个子模块 `card` / `config` /
//! `runtime` 自 2026-10-11（C02 门面收窄）起转 `pub(crate)`：crate 内深路径
//! `crate::sys_operation::card::…` 不变，对外只走下方根平铺清单。
//!
//! 公开面 = 9 项：
//! - `card`：`SysOperationCard`（承 `common::schema::BaseCard`）、`OperationMode`
//! - `config`：`LocalWorkConfig`
//! - `runtime`：`SysOperationRuntime`，以及它公开方法签名里的五个 outcome 值类型
//!   `CodeOutcome` / `CmdOutcome` / `ReadFileOutcome` / `WriteFileOutcome` / `FileEntry`
//!   —— 后五者不随根导出即成"不可命名类型"（`private_interfaces`），故一并平铺。
//!
//! 外部路径即 `openjiuwen_core::sys_operation::…`。

pub(crate) mod card;
pub(crate) mod config;
pub(crate) mod runtime;

// —— 根平铺：消费方（py / napi / jni）按最短路径取用 ——
pub use card::{OperationMode, SysOperationCard};
pub use config::LocalWorkConfig;
pub use runtime::{
    CmdOutcome, CodeOutcome, FileEntry, ReadFileOutcome, SysOperationRuntime, WriteFileOutcome,
};
