//! Iterator-like stream with an explicit close hook for early termination.
//!
//! Ported from `com.openjiuwen.core.operator.OperatorStream<T>` (Java
//! `interface extends Iterator<T>, AutoCloseable`) + the package-private
//! `ContextClosingStream<T>` impl.
//!
//! ## Java → Rust mapping
//!
//! Java's `OperatorStream` is a synchronous `Iterator<T> + AutoCloseable` with a
//! `static wrap(Iterator, Runnable onClose)` factory. `ContextClosingStream`
//! uses `java.lang.ref.Cleaner` as a GC safety-net to guarantee `onClose` runs
//! exactly once when the stream is consumed / closed / errored / abandoned.
//!
//! Rust's operators wrap an **async** `futures::Stream<Item = Result<T, BaseError>>`
//! (because the underlying `Model::stream` returns one), so `OperatorStream<T>`
//! here is a newtype around `Pin<Box<dyn Stream<Item = Result<T, BaseError>> + Send>>`
//! that itself implements `futures::Stream` (delegating) and `Drop` (running
//! `on_close` exactly once — the `Cleaner` safety-net + explicit `close()`
//! collapse to Rust's RAII `Drop`). Consumers use `StreamExt` (not `Iterator`).

use std::fmt;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use futures::Stream;
use serde_json::Value;

use crate::common::exception::BaseError;

/// Boxed async stream of `Result<T, BaseError>` items — the delegate shape
/// `OperatorStream<T>` wraps. `T` must be `Send + 'static` to cross the
/// async-runtime boundary (mirrors Java's stream chunk types such as
/// `AssistantMessageChunk`).
pub type BoxStream<T> = Pin<Box<dyn Stream<Item = Result<T, BaseError>> + Send>>;

/// `on_close` hook type. Stored as `Option` inside a `Mutex` so both the
/// `Stream::poll_next` "stream ended" path and the `Drop` path can take-and-run
/// it exactly once (mirrors Java `CleanupAction.isClosed` volatile flag).
type OnClose = Arc<Mutex<Option<Box<dyn FnOnce() + Send + Sync>>>>;

/// Iterator-like stream with an explicit close hook (Java `OperatorStream<T>`).
///
/// Wraps an async `Stream<Item = Result<T, BaseError>>` and guarantees `on_close`
/// runs exactly once when any of the following occurs (mirrors Java's contract):
/// - all elements are consumed (`poll_next` returns `Poll::Ready(None)`)
/// - an `Err` item is yielded (Java closes on `RuntimeException | Error`)
/// - the stream is dropped (RAII — the Java `Cleaner` GC safety-net equivalent)
///
/// Consume with `futures::StreamExt` (e.g. `while let Some(item) = stream.next().await`).
pub struct OperatorStream<T: Send + 'static> {
    inner: BoxStream<T>,
    on_close: OnClose,
}

impl<T: Send + 'static> OperatorStream<T> {
    /// Wrap a delegate async stream with automatic context cleanup. Mirrors Java
    /// `OperatorStream.wrap(Iterator, Runnable onClose)`. The returned stream
    /// guarantees `on_close` is invoked exactly once on termination (see type doc).
    pub fn wrap<S, F>(delegate: S, on_close: F) -> Self
    where
        S: Stream<Item = Result<T, BaseError>> + Send + 'static,
        F: FnOnce() + Send + Sync + 'static,
    {
        Self {
            inner: Box::pin(delegate),
            on_close: Arc::new(Mutex::new(Some(Box::new(on_close)))),
        }
    }

    /// Wrap without an `on_close` hook (no-op cleanup). Useful for operators
    /// whose delegate stream already owns its cleanup (e.g. a `Model::stream`
    /// that needs no operator-context clear).
    pub fn without_close<S: Stream<Item = Result<T, BaseError>> + Send + 'static>(
        delegate: S,
    ) -> Self {
        Self {
            inner: Box::pin(delegate),
            on_close: Arc::new(Mutex::new(None)),
        }
    }

    /// Run `on_close` if it has not already been run. Idempotent — safe to
    /// call from both `poll_next` (stream ended) and `Drop`. Equivalent to
    /// Java `ContextClosingStream.CleanupAction.run()` guarded by
    /// `volatile boolean isClosed`.
    fn run_on_close(&self) {
        if let Ok(mut guard) = self.on_close.lock() {
            if let Some(f) = guard.take() {
                f();
            }
        }
        // lock poisoned → nothing we can do; mirror Java's best-effort close.
    }
}

impl<T: Send + 'static> Stream for OperatorStream<T> {
    type Item = Result<T, BaseError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        // Safety: `inner` is a `Pin<Box<...>>` stored behind `&mut self`; we
        // never move it out, only re-borrow the inner pinned stream. This is
        // the standard `newtype around Box<dyn Stream>` projection.
        //
        // `Pin::get_unchecked_mut(self)` consumes `self: Pin<&mut Self>` and
        // returns `&mut Self`; we bind that to `this` so we can still call
        // `run_on_close(&self)` after polling (the original `self` is moved,
        // but `this` owns the `&mut Self` for the rest of the body).
        let this: &mut Self = unsafe { self.get_unchecked_mut() };
        let inner: &mut BoxStream<T> = this.get_mut_inner();
        match inner.as_mut().poll_next(cx) {
            Poll::Ready(None) => {
                // Stream ended → run cleanup (Java `hasNext`/`next` close on !hasNext).
                this.run_on_close();
                Poll::Ready(None)
            }
            Poll::Ready(Some(Err(e))) => {
                // Error surfaced → close (Java catches RuntimeException|Error → close).
                this.run_on_close();
                Poll::Ready(Some(Err(e)))
            }
            other => other,
        }
    }
}

impl<T: Send + 'static> Drop for OperatorStream<T> {
    fn drop(&mut self) {
        // RAII safety-net — the Java `Cleaner`-registered `CleanupAction`
        // equivalent: if the stream is abandoned without being fully consumed,
        // `Drop` still runs `on_close`.
        self.run_on_close();
    }
}

// ---- helpers ----

impl<T: Send + 'static> OperatorStream<T> {
    /// Internal accessor for the boxed delegate stream (the projection target
    /// used by `poll_next`). Returns `&mut Pin<Box<dyn Stream...>>`.
    fn get_mut_inner(&mut self) -> &mut BoxStream<T> {
        &mut self.inner
    }
}

impl<T: Send + 'static + fmt::Debug> fmt::Debug for OperatorStream<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorStream").finish_non_exhaustive()
    }
}

/// Convenience: the most common streamed chunk type carried by LLM operators —
/// `serde_json::Value` (mirrors Java `OperatorStream<?>` where `?` is erased at
/// the trait boundary). Concrete operators specialize, e.g.
/// `OperatorStream<AssistantMessageChunk>`.
pub type ValueStream = OperatorStream<Value>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{system_error, StatusCode};
    use futures::stream;
    use futures::StreamExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn _okv<T: Send + 'static>(items: Vec<T>) -> BoxStream<T> {
        Box::pin(stream::iter(items.into_iter().map(Ok::<T, BaseError>)))
    }

    #[tokio::test]
    async fn wrap_runs_on_close_when_stream_ends() {
        let closed = Arc::new(AtomicBool::new(false));
        let cb = closed.clone();
        let mut s = OperatorStream::wrap(
            stream::iter(vec![Ok::<i32, BaseError>(1), Ok(2), Ok(3)]),
            move || {
                cb.store(true, Ordering::SeqCst);
            },
        );
        let collected: Vec<Result<i32, BaseError>> = s.by_ref().collect().await;
        assert_eq!(collected.len(), 3);
        // Stream ended → on_close ran (no Drop needed yet).
        assert!(closed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn wrap_runs_on_close_on_drop_without_consume() {
        // Mirrors Java's `Cleaner` safety-net: abandoned stream runs on_close on Drop.
        let closed = Arc::new(AtomicBool::new(false));
        let cb = closed.clone();
        {
            let _s = OperatorStream::wrap(
                stream::iter(vec![Ok::<i32, BaseError>(1), Ok(2), Ok(3)]),
                move || cb.store(true, Ordering::SeqCst),
            );
            // dropped here without consuming
        }
        assert!(closed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn on_close_runs_exactly_once() {
        // Mirrors Java `CleanupAction.isClosed` guard: even if both stream-end
        // and Drop fire, the hook runs once.
        let count = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let cb = count.clone();
        {
            let mut s =
                OperatorStream::wrap(stream::iter(vec![Ok::<i32, BaseError>(1)]), move || {
                    cb.fetch_add(1, Ordering::SeqCst);
                });
            let _ = s.by_ref().collect::<Vec<_>>().await; // ends stream → +1
                                                          // explicit drop runs on_close again path — but it's already taken.
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn wrap_runs_on_close_on_error_item() {
        // Mirrors Java `hasNext`/`next` close on RuntimeException|Error: an
        // `Err` item in the stream surfaces as an error and triggers close.
        let closed = Arc::new(AtomicBool::new(false));
        let cb = closed.clone();
        let mut s: OperatorStream<i32> = OperatorStream::wrap(
            stream::iter(vec![
                Ok(1),
                Err(system_error(StatusCode::SessionError, "boom")),
            ]),
            move || cb.store(true, Ordering::SeqCst),
        );
        let first = s.next().await;
        assert!(first.is_some_and(|r| r.is_ok()));
        let second = s.next().await;
        assert!(second.is_some_and(|r| r.is_err()));
        assert!(closed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn without_close_is_noop() {
        // No on_close hook → Drop/poll-end are no-ops (no panic, no close).
        let mut s =
            OperatorStream::without_close(stream::iter(vec![Ok::<i32, BaseError>(1), Ok(2)]));
        let collected: Vec<_> = s.by_ref().collect().await;
        assert_eq!(collected.len(), 2);
        // Drop hereafter should not panic.
    }
}
