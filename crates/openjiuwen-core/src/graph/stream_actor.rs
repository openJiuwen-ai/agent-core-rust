//! Actor-manager lifecycle interface.
//!
//! Ported from `com.openjiuwen.core.graph.stream_actor.ActorManager` (concrete
//! class in Java). The session layer holds `Option<Arc<dyn ActorManager>>` and
//! calls `shutdown()` on teardown. The full concrete stream-actor engine
//! (reverse graph, `StreamActor`s, virtual-thread pools) stays Java; only the
//! lifecycle interface the session depends on is sunk.

/// Actor-manager interface (Java `ActorManager`, concrete). The session layer
/// holds `Option<Arc<dyn ActorManager>>` and calls `shutdown()` on teardown.
/// The full concrete stream-actor engine (reverse graph, `StreamActor`s) stays
/// Java; only the lifecycle interface session depends on is sunk.
pub trait ActorManager: Send + Sync {
    /// Signal all stream actors to shut down (release resources).
    fn shutdown(&self);
    /// Block until all in-flight stream actors have completed.
    fn await_completion(&self);
}
