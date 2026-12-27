use std::time::Duration;
/// 只让已就绪的任务运行，虚拟时钟由测试显式推进。
pub(super) async fn pump() {
    for _ in 0..128 {
        tokio::task::yield_now().await;
    }
}
pub(super) async fn advance(ms: u64) {
    tokio::time::advance(Duration::from_millis(ms)).await;
    pump().await;
}
