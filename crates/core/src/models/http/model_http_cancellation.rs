/// 提前停止读取或未轮询即丢弃响应时，至多调用一次取消回调。
#[derive(Default)]
pub struct ModelHttpCancellation(Option<Box<dyn FnOnce() + Send>>);
impl ModelHttpCancellation {
    /// 绑定传输取消回调。
    pub fn new(cancel: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(cancel)))
    }
    /// 主动取消，重复调用无效。
    pub fn cancel(&mut self) {
        if let Some(f) = self.0.take() {
            f()
        }
    }
    /// 正常读取结束后撤销取消回调。
    pub fn complete(&mut self) {
        self.0.take();
    }
}
impl Drop for ModelHttpCancellation {
    fn drop(&mut self) {
        self.cancel()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    #[test]
    fn cancel_only_once() {
        let n = Arc::new(AtomicUsize::new(0));
        let count = n.clone();
        let mut handle = ModelHttpCancellation::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        handle.cancel();
        drop(handle);
        assert_eq!(n.load(Ordering::SeqCst), 1);
    }
}
