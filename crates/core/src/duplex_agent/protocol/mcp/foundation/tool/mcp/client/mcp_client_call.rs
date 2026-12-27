//! 一次调用拿到不可变的连接快照。重连时只允许重新执行读操作。
use std::future::Future;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Replay {
    Read,
    Never,
}

/// 在指定代连接上构造一次异步请求。调用方负责持有该代的读锁。
pub(super) trait McpClientCall<C, F: Future> {
    fn apply(&self, client: C) -> F;
}

impl<C, F: Future, A: Fn(C) -> F> McpClientCall<C, F> for A {
    fn apply(&self, client: C) -> F {
        self(client)
    }
}
