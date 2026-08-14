//! 迁移自 `reactive/ReactiveAdaptersTest.java`。
//!
//! Rust 侧对应 `openjiuwen_core::common::reactive`。Java 用 Project Reactor（`Mono`/`Flux` +
//! StepVerifier）；Rust 用 `tokio::task::spawn_blocking` + `async_stream`，测试用
//! `#[tokio::test]` + `futures::StreamExt::collect`。
//!
//! 仅迁移可直接对照的发射语义（值 / 副作用 / 顺序 / 空流）。StepVerifier 的
//! cleanup callback 与 cancel 语义因 Rust 无对应 callback API（由 `Drop` 处理），
//! 见 `mod.rs`。

use openjiuwen_core::common::reactive::{from_callable, from_iterator, from_runnable};
use futures::StreamExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn from_callable_emits_value_and_completes() {
    let r = from_callable(|| "hello").await.unwrap();
    assert_eq!(r, "hello");
}

#[tokio::test]
async fn from_runnable_executes_side_effect() {
    let flag = Arc::new(AtomicBool::new(false));
    let f = flag.clone();
    from_runnable(move || f.store(true, Ordering::SeqCst))
        .await
        .unwrap();
    assert!(flag.load(Ordering::SeqCst));
}

#[tokio::test]
async fn from_iterator_emits_all_elements_in_order() {
    let s = from_iterator(vec![1, 2, 3, 4, 5].into_iter());
    let collected: Vec<i32> = s.collect().await;
    assert_eq!(collected, vec![1, 2, 3, 4, 5]);
}

#[tokio::test]
async fn from_iterator_empty_streams_nothing() {
    let s: Vec<i32> = from_iterator(std::iter::empty::<i32>()).collect().await;
    assert!(s.is_empty());
}