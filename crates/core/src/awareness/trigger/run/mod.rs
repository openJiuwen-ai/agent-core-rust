//! 触发执行（Java `trigger.run` 包：`RetryPolicy` / `TriggerRunWorker`）。
//!
//! - [`RetryPolicy`]：单次执行的超时预算与重试退避——指数退避
//!   `backoffBase * 2^(attempt-1)`，**非幂等动作不重试**（design §4.5 的
//!   产品语义，Java 现状照搬）。
//! - [`TriggerRunWorker`]：claim / dispatch / retry / recover 循环。一个
//!   确定性单步是
//!   [`run_once`](TriggerRunWorker::run_once)（D3：`pub(crate) async fn`，
//!   Java package-visible `runOnce(Instant)` 的对应物）；observer 事件在
//!   持久化之后发（design §4.4）。
//!
//! `TriggerRunWithRetryTest` 的纯模型部分（`TriggerRun::with_retry`）已在
//! T05 随 `model/run.rs` 对齐，不在此重复。

mod retry_policy;
mod worker;

pub use retry_policy::RetryPolicy;
pub use worker::{CancelOutcome, CancelType, TriggerRunWorker};
