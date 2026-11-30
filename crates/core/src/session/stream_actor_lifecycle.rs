//! The session's narrow view of a stream actor manager: shutdown only.
//!
//! Java `BaseSession.close()` calls `actorManager.shutdown()` — the session
//! never touches the rest of the manager surface. The full interface names
//! graph-domain vocabulary (`ComponentAbility` / `InputValue` / `StreamCb`),
//! so a session-side field typed `Arc<dyn ActorManager>` was an upward
//! `session → graph` edge for the sake of **one method**.
//!
//! Hence this port: the session stores `Arc<dyn StreamActorLifecycle>`, and
//! the graph side declares
//! [`ActorManager: StreamActorLifecycle`](crate::graph::stream_actor::ActorManager)
//! (a legal `L3 → L2` reference) so the two views stay one object. An
//! `Arc<StreamActorManager>` unsize-coerces to either; Rust cannot go back
//! from the narrow trait object to the wide one (no supertrait-object
//! upcast, and `Arc::downcast` needs a `Sized` target), which is exactly why
//! the vertex takes the wide handle by injection instead of asking the
//! session — see the design doc §5.3 (2026-10-08, 「β 倒置」).

/// The lifecycle half of a stream actor manager (Java `ActorManager.shutdown`).
///
/// `graph::stream_actor::ActorManager` extends this trait; implementors
/// therefore satisfy both views with one impl pair (`StreamActorManager`
/// implements `shutdown` here and the remaining seven methods there).
pub trait StreamActorLifecycle: Send + Sync {
    /// Signal all stream actors to shut down (release resources).
    ///
    /// Java `BaseSession.close()` / `SubWorkflowSession.close()` call this;
    /// the graph's streaming pipeline never does.
    fn shutdown(&self);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct RecordingLifecycle {
        shutdown_called: Arc<AtomicBool>,
    }

    impl StreamActorLifecycle for RecordingLifecycle {
        fn shutdown(&self) {
            self.shutdown_called.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn lifecycle_port_is_object_safe_and_holdable() {
        // the shape session/internal.rs stores: Option<Arc<dyn _>>
        let flag = Arc::new(AtomicBool::new(false));
        let port: Option<Arc<dyn StreamActorLifecycle>> = Some(Arc::new(RecordingLifecycle {
            shutdown_called: flag.clone(),
        }));
        port.expect("port").shutdown();
        assert!(flag.load(Ordering::SeqCst));
    }
}
