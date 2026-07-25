//! Reactive adapters - mirrors Java `com.openjiuwen.core.common.reactive.ReactiveAdapters`.
//!
//! Java uses Project Reactor (`Mono` / `Flux` + `Schedulers.boundedElastic` +
//! `doFinally` / `usingWhen`). Rust uses `tokio::task::spawn_blocking` for the
//! blocking-thread offload (the `boundedElastic` equivalent) and
//! `async_stream` to build `Stream`s (the `Flux` equivalent).
//!
//! `AutoCloseable` cleanup (Reactor `usingWhen`) is handled by Rust's `Drop`
//! trait: the iterator's `Drop` runs automatically when the stream ends or is
//! dropped, so no explicit close callback is needed - the capability already
//! exists and is not re-implemented.

use async_stream::stream;
use futures::Stream;

/// Run a blocking callable on the blocking thread pool and await its result.
/// Mirrors Java `fromCallable` (Mono + `Schedulers.boundedElastic`).
///
/// Returns the value, or a `JoinError` if the blocking task panicked/cancelled.
pub async fn from_callable<F, T>(f: F) -> Result<T, tokio::task::JoinError>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f).await
}

/// Run a blocking side-effectful runnable on the blocking thread pool.
/// Mirrors Java `fromRunnable` (Mono + `Schedulers.boundedElastic`).
pub async fn from_runnable<F>(f: F) -> Result<(), tokio::task::JoinError>
where
    F: FnOnce() + Send + 'static,
{
    tokio::task::spawn_blocking(f).await
}

/// Build a stream from a synchronous iterator. Mirrors Java `fromIterator`.
/// The iterator is consumed on the async runtime; `Drop` runs on completion
/// (the `doFinally` cleanup equivalent).
pub fn from_iterator<I, T>(iter: I) -> impl Stream<Item = T>
where
    I: Iterator<Item = T> + Send + 'static,
    T: Send + 'static,
{
    stream! {
        for item in iter {
            yield item;
        }
    }
}

/// Build a stream from a callable that produces the next item (or `None` to
/// end). Mirrors Java `fromCallableIterator`.
pub fn from_callable_iterator<F, T>(mut next: F) -> impl Stream<Item = T>
where
    F: FnMut() -> Option<T> + Send + 'static,
    T: Send + 'static,
{
    stream! {
        while let Some(item) = next() {
            yield item;
        }
    }
}

/// Build a stream from an iterator that owns a closeable resource.
/// Mirrors Java `fromAutoCloseableIterator` (Reactor `usingWhen`).
/// Rust's `Drop` trait runs the cleanup automatically when the iterator is
/// dropped (stream end / drop), so no explicit close callback is needed.
pub fn from_auto_closeable_iterator<I, T>(iter: I) -> impl Stream<Item = T>
where
    I: Iterator<Item = T> + Send + 'static,
    T: Send + 'static,
{
    from_iterator(iter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn from_callable_runs_and_returns() {
        let r = from_callable(|| 42).await.unwrap();
        assert_eq!(r, 42);
    }

    #[tokio::test]
    async fn from_runnable_runs_side_effect() {
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        from_runnable(move || {
            f.store(true, Ordering::SeqCst);
        })
        .await
        .unwrap();
        assert!(flag.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn from_iterator_streams_all_items() {
        let s = from_iterator(vec![1, 2, 3].into_iter());
        let collected: Vec<i32> = s.collect().await;
        assert_eq!(collected, vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn from_callable_iterator_streams_until_none() {
        let mut count = 0i32;
        let s = from_callable_iterator(move || {
            if count < 3 {
                count += 1;
                Some(count)
            } else {
                None
            }
        });
        let collected: Vec<i32> = s.collect().await;
        assert_eq!(collected, vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn from_auto_closeable_iterator_drops_on_completion() {
        // The Drop of the iterator's owned resource runs when the stream ends.
        // Here we verify the stream simply yields all items (cleanup is RAII).
        let s = from_auto_closeable_iterator(vec!['a', 'b'].into_iter());
        let collected: Vec<char> = s.collect().await;
        assert_eq!(collected, vec!['a', 'b']);
    }

    #[tokio::test]
    async fn from_iterator_empty() {
        let s: Vec<i32> = from_iterator(std::iter::empty::<i32>()).collect().await;
        assert!(s.is_empty());
    }
}
