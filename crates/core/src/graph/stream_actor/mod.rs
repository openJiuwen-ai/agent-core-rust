//! Actor-manager interface and the stream-actor engine.
//!
//! Ported from `com.openjiuwen.core.graph.stream_actor.ActorManager` (concrete
//! class in Java). The session layer holds `Option<Arc<dyn
//! StreamActorLifecycle>>` — the `shutdown()` half — and calls it on teardown;
//! the wide [`ActorManager`] surface is graph-internal (injected into the
//! vertex at compile). The full concrete stream-actor engine (reverse graph,
//! `StreamActor`s, virtual-thread pools) stays Java; only the lifecycle
//! interface the session depends on is sunk.
//!
//! # Layout
//!
//! The single file became a directory (Python package layout, design §6):
//!
//! - this module — the vertex-facing surface landed with C17 (the
//!   [`ActorManager`] trait + [`StreamTransform`] helpers; module docs below).
//! - [`base`] — the actor engine itself (C18, `base.py`): [`StreamConsumer`],
//!   [`StreamGraph`], [`StreamPayload`], [`StreamActor`]'s discard cascade and
//!   task lifecycle, `base::StreamProcessor`'s queue → per-path routing state
//!   machine, and the end-frame/producer-id frame helpers.
//! - `manager` — the concrete [`ActorManager`] over a reverse stream graph
//!   (C19, `manager.py`): [`StreamActorManager`].
//!
//! # C17: the vertex-facing streaming surface
//!
//! Python's vertex reaches back into the manager for the stream-in/stream-out
//! pipeline (`_pre_stream`/`_post_stream`/`_process_chunk`, vertex.py:569-654)
//! and `call`'s producer bookkeeping (vertex.py:705-706). Python ducks those
//! calls through `self._session.actor_manager()` with no interface; Rust
//! grows the trait to the full call surface (design §5.4/§6.1) so the vertex
//! compiles against it. The concrete implementation is
//! [`StreamActorManager`](manager::StreamActorManager) (C19); the session
//! tests' doubles still implement the trait directly.
//!
//! # Divergences (documented)
//!
//! - Python's `sub_workflow_stream` queue carries `Any` — bare payload values
//!   plus the `StreamEmitter.END_FRAME` string sentinel, compared with `==`
//!   at the receiver (workflow.py:612/644). Rust's
//!   [`AsyncStreamQueue`](crate::session::stream_emitter::AsyncStreamQueue)
//!   is `OutputSchema`-typed, so the graph adopts a wire convention:
//!   **data frames ride in `payload` with an empty `type`, the end sentinel
//!   uses `type = END_FRAME`**. The receiver (workflow port, C28) unwraps
//!   accordingly.
//! - Python's `should_sanitize_stream_source` is duck-probed with `getattr`
//!   (vertex.py:524-526) and managers *without* the method make the source
//!   "not pending". On the trait the method always exists (§5.4 default
//!   `false` = source not known inactive); only hand-written Python mocks
//!   ever hit the no-attribute branch.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;

use crate::common::constants::END_FRAME;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::graph::executable::InputValue;
use crate::graph::io::ComponentAbility;
use crate::session::stream_actor_lifecycle::StreamActorLifecycle;
use crate::session::stream_emitter::AsyncStreamQueue;
use crate::session::utils::get_by_schema;
use serde_json::Value;

pub mod base;
pub mod manager;

pub use base::{DoneCallback, StreamActor, StreamConsumer, StreamGraph, StreamPayload};
pub use manager::StreamActorManager;

/// Per-chunk callback handed to [`ActorManager::consume`] (Python
/// `stream_callable`, vertex.py:580-585): the vertex logs each consumed chunk
/// and traces it with `send=False`.
pub type StreamCb = Arc<dyn Fn(Value) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Python `StreamTransform` (manager.py:17-25) — stateless chunk
/// transformers. Python reaches them through the manager's `stream_transform`
/// property; Rust call sites use the associated functions directly and the
/// property sits on the concrete manager
/// ([`StreamActorManager::stream_transform`](manager::StreamActorManager)).
pub struct StreamTransform;

impl StreamTransform {
    /// `get_by_defined_transformer` — apply a programmatic transformer.
    ///
    /// Python configs carry live callables as non-dict schemas; JSON cannot,
    /// so this serves programmatic callers only (the same split as
    /// `State::get_inputs_by_transformer`).
    pub fn get_by_defined_transformer(
        origin_message: &Value,
        transformer: &dyn Fn(&Value) -> Value,
    ) -> Value {
        transformer(origin_message)
    }

    /// `get_by_default_transformer` — project a chunk by the stream outputs
    /// schema (`get_by_schema`).
    pub fn get_by_default_transformer(
        origin_message: &Value,
        stream_inputs_schema: &Value,
    ) -> Value {
        get_by_schema(stream_inputs_schema, origin_message).unwrap_or(Value::Null)
    }
}

/// The end-sentinel frame for the sub-workflow stream (Python
/// `StreamEmitter.END_FRAME` sent through the queue, compared by string
/// equality; see the module docs' wire convention).
pub fn end_frame() -> crate::session::stream::OutputSchema {
    crate::session::stream::OutputSchema::new(END_FRAME, 0, Value::Null)
}

/// Actor-manager interface (Java `ActorManager`, concrete).
///
/// The vertex drives the streaming pipeline through this trait. The session
/// layer holds only the narrow supertrait
/// [`StreamActorLifecycle`] (its `shutdown()` on teardown) — an
/// `Arc<StreamActorManager>` serves both views by unsize coercion, and the
/// vertex takes this wide handle by injection (design doc §5.3, 2026-10-08).
#[async_trait]
pub trait ActorManager: StreamActorLifecycle {
    /// Block until all in-flight stream actors have completed.
    fn await_completion(&self);
    /// Python `sub_workflow_stream()` (manager.py:66-70) — the sub-graph's
    /// aggregate stream. Non-sub-graph managers error (Python raises
    /// `GRAPH_STREAM_ACTOR_EXECUTION_ERROR`). Frame convention: module docs.
    fn sub_workflow_stream(&self) -> Result<AsyncStreamQueue, BaseError>;
    /// Python `mark_producer_done` (manager.py:76-80) — append `producer_id`
    /// to the workflow state's `finished_stream_nodes`.
    fn mark_producer_done(&self, producer_id: &str);
    /// Python `produce` (manager.py:107-120) — forward a chunk to every
    /// stream consumer of `producer_id`; `first_frame` gates consumer-side
    /// actor spawn.
    async fn produce(
        &self,
        producer_id: &str,
        content: Value,
        ability: ComponentAbility,
        first_frame: bool,
    ) -> Result<(), BaseError>;
    /// Python `end_message` (manager.py:122-123) — `produce` an
    /// `END_{producer_id}` sentinel.
    async fn end_message(
        &self,
        producer_id: &str,
        ability: ComponentAbility,
    ) -> Result<(), BaseError>;
    /// Python `consume` (manager.py:125-139) — build the consumer's stream
    /// input map (the schema's shape with a chunk stream at each `${ref}`
    /// leaf; Python parks an `AsyncGenerator` per leaf) and replay
    /// end-frames for producers that already finished.
    async fn consume(
        &self,
        consumer_id: &str,
        ability: ComponentAbility,
        schema: Option<&Value>,
        cb: Option<StreamCb>,
    ) -> Result<InputValue, BaseError>;
    /// Python `should_sanitize_stream_source` (manager.py:79-96) — whether a
    /// stream source is known to be inactive for this run. Default `false`
    /// (design §5.4); the Python no-attribute fallback is unrepresentable
    /// (module docs).
    fn should_sanitize_stream_source(&self, _consumer_id: &str, _producer_id: &str) -> bool {
        false
    }
}

/// The non-sub-graph `sub_workflow_stream` error (Python manager.py:66-70).
pub fn not_sub_graph_error() -> BaseError {
    build_error(
        StatusCode::GraphStreamActorExecutionError,
        "only sub graph has sub_workflow_stream",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_transformer_projects_by_schema() {
        let chunk = json!({"a": {"b": 1}, "c": 2});
        let schema = json!({"x": "${a.b}"});
        let out = StreamTransform::get_by_default_transformer(&chunk, &schema);
        assert_eq!(out, json!({"x": 1}));
        // Missing ref -> null projection (get_by_schema semantics).
        let schema = json!({"x": "${missing.key}"});
        let out = StreamTransform::get_by_default_transformer(&chunk, &schema);
        assert_eq!(out["x"], json!(null));
    }

    #[test]
    fn defined_transformer_applies_the_callable() {
        let out = StreamTransform::get_by_defined_transformer(&json!({"a": 1}), &|v| {
            json!({"doubled": v["a"].as_i64().unwrap_or(0) * 2})
        });
        assert_eq!(out, json!({"doubled": 2}));
    }

    #[test]
    fn end_frame_carries_the_sentinel_type() {
        let frame = end_frame();
        assert_eq!(frame.type_, END_FRAME);
        assert_eq!(frame.payload, serde_json::Value::Null);
    }
}
