//! Migrated from Java
//! `extension-contract/.../integration/ConcurrentContextEngineFunctionalTest.java`.
//!
//! Rust differences:
//! - `ConcurrentContextEngine` is a documented name-mirror in core
//!   (`context::concurrent_context_engine` is crate-internal); callers serialize
//!   a `ContextEngine` behind their own lock. This test uses
//!   `tokio::sync::Mutex<ContextEngine>` to express the same public contract.
//! - Rust `ContextEngine` keys contexts by `sessionId` only, so the Java
//!   `(contextId, sessionId)` scoping and `clearContextBySession` APIs collapse
//!   into `create_context(session_id)` / `clear_context(session_id)`.
//! - `saveContexts(session, null)` writes the session's message snapshot to the
//!   checkpointer rather than persisting a `state["context"]` map; the Java
//!   state-map assertions have no Rust counterpart and are not ported.

use std::sync::Arc;
use std::time::Duration;

use openjiuwen_core::context::{ContextEngine, ContextEngineConfig};
use openjiuwen_core::session::AgentSessionApi;
use openjiuwen_agent_core_tests::user_message;
use tokio::sync::{Barrier, Mutex};

fn new_engine() -> ContextEngine {
    ContextEngine::new(ContextEngineConfig::default())
}

#[test]
fn create_get_clear_should_be_scoped_by_session() {
    let mut engine = new_engine();
    let session_a = AgentSessionApi::with_id(Some("session-a"));
    let session_b = AgentSessionApi::with_id(Some("session-b"));

    let a = engine.create_context(session_a.session_id());
    let b = engine.create_context(session_b.session_id());
    assert_eq!(a.session_id(), "session-a");
    assert_eq!(b.session_id(), "session-b");
    assert!(engine.get_context("session-a").is_some());
    assert!(engine.get_context("session-b").is_some());
    assert!(engine.get_context("unknown").is_none());

    engine.clear_context("session-a");
    assert!(engine.get_context("session-a").is_none());
    assert!(engine.get_context("session-b").is_some());

    engine.clear_context("session-b");
    assert!(engine.get_context("session-b").is_none());
}

#[tokio::test]
async fn concurrent_creators_for_same_session_share_one_context() {
    let engine = Arc::new(Mutex::new(new_engine()));
    let barrier = Arc::new(Barrier::new(2));

    let mut handles = Vec::new();
    for _ in 0..2 {
        let engine = engine.clone();
        let barrier = barrier.clone();
        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            engine.lock().await.create_context("same")
        }));
    }

    let first = handles.remove(0).await.unwrap();
    let second = handles.remove(0).await.unwrap();

    // ModelContext is cloned out of the engine; both clones share the same
    // token-counter Arc, proving one cached context instance was returned.
    assert!(Arc::ptr_eq(
        first.token_counter().expect("counter"),
        second.token_counter().expect("counter")
    ));
    assert_eq!(
        engine.lock().await.get_context("same").map(|c| c.session_id()),
        Some("same")
    );
}

#[tokio::test]
async fn background_context_churn_should_not_remove_foreground_context() {
    let engine = Arc::new(Mutex::new(new_engine()));
    {
        let mut guard = engine.lock().await;
        for i in 0..50 {
            guard.create_context(&format!("fg-{i}"));
        }
    }

    let background = {
        let engine = engine.clone();
        tokio::spawn(async move {
            for i in 0..50 {
                let mut guard = engine.lock().await;
                guard.create_context(&format!("bg-{i}"));
                if i % 10 == 9 {
                    guard.clear_context("bg-0");
                }
            }
        })
    };

    let foreground = {
        let engine = engine.clone();
        tokio::spawn(async move {
            let mut guard = engine.lock().await;
            let mut ctx = guard.create_context("fg-0");
            ctx.add_messages(vec![user_message("keep")]).await;
            guard.update_context("fg-0", ctx);
        })
    };

    tokio::time::timeout(Duration::from_secs(5), async {
        background.await.unwrap();
        foreground.await.unwrap();
    })
    .await
    .expect("concurrent tasks complete");

    let guard = engine.lock().await;
    let fg = guard.get_context("fg-0").expect("foreground context kept");
    assert_eq!(fg.get_messages().len(), 1);
    assert_eq!(fg.get_messages()[0].content_str(), "keep");
}
