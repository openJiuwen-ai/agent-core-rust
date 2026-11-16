//! timeout + Cancellation 切片工具（方案 §六-5）。
//!
//! `finish_login` / `pair` 内部是长循环（最长 300 s）。直接封成阻塞调用会长期
//! 占死 SA 线程；这里对每个 future 做 `timeout(timeout_ms)`，超时就
//! `Cancellation::cancel()` 掉这一轮等待并返回 `Slice::Pending`，调用方再调
//! 一次即可。安全性依据：
//! - 二维码状态与 token 都在微信服务端，本地取消不改变服务端状态；
//! - `qr.created` 是对象字段，跨切片保留，300 s 总期限不受切片影响；
//! - 每轮退出释放 `receive_guard`，下一轮可重入。

use openjiuwen_gateway::types::Cancellation;
use std::time::Duration;
use tokio::runtime::Runtime;

pub enum Slice<T> {
    /// future 完成（含 gateway 错误，交调用方按 Error 映射）。
    Done(openjiuwen_gateway::Result<T>),
    /// 本轮切片超时：已 cancel 本轮等待，可重入。
    Pending,
}

/// 在 `runtime` 上对 `fut` 做限时等待；超时则取消本轮（cancel token）。
pub fn slice<T>(
    runtime: &Runtime,
    timeout_ms: u32,
    cancel: &Cancellation,
    fut: impl std::future::Future<Output = openjiuwen_gateway::Result<T>>,
) -> Slice<T> {
    let dur = Duration::from_millis(timeout_ms.max(1) as u64);
    match runtime.block_on(async { tokio::time::timeout(dur, fut).await }) {
        Ok(result) => Slice::Done(result),
        Err(_elapsed) => {
            // 本地取消本轮：释放 receive_guard，服务端状态不受影响。
            cancel.cancel();
            Slice::Pending
        }
    }
}
