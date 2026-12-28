//! Migrated from Java `agent-core-contract/.../context/ContextEngineContractTest.java`.
//!
//! Rust differences documented in `README.md`:
//! - `ContextEngine` keys contexts by `sessionId` only; `context_id` is metadata
//!   on `ModelContext` and is not normalized (dots are preserved).
//! - `create_context` returns a clone of the stored context; callers write
//!   mutations back with `update_context`.
//! - `add_messages` / `get_context_window` are async.
//! - `get_messages_with` / `pop_messages` take `usize`; invalid zero window /
//!   dialogue-round values panic via `assert!`.
//! - There is no standalone `statistic()` or `reloader_tool()` on `ModelContext`;
//!   token/message stats come from `ContextWindow::statistic`.

use std::collections::HashMap;

use openjiuwen_core::context::{
    ContextEngine, ContextEngineConfig, ContextWindow, ModelContext, ProcessorContext,
};
use openjiuwen_core::session::AgentSessionApi;
use openjiuwen_agent_core_tests::{assistant_message, system_message, tool_message, user_message};
use serde_json::json;

fn new_engine() -> ContextEngine {
    ContextEngine::new(ContextEngineConfig::default())
}

fn roles(messages: &[openjiuwen_core::models::BaseMessage]) -> Vec<&str> {
    messages.iter().map(|m| m.role.as_str()).collect()
}

#[test]
fn create_context_caches_per_session_and_separates_sessions() {
    let mut engine = new_engine();
    let s1 = AgentSessionApi::with_id(Some("s1"));
    let s2 = AgentSessionApi::with_id(Some("s2"));

    let mut c1 = engine.create_context(s1.session_id());
    c1.set_context_id("ctx");
    engine.update_context(s1.session_id(), c1.clone());
    let c1_again = engine.create_context(s1.session_id());
    let mut c2 = engine.create_context(s2.session_id());
    c2.set_context_id("ctx");
    engine.update_context(s2.session_id(), c2);

    assert_eq!(c1_again.context_id(), "ctx");
    assert_eq!(c1.context_id(), "ctx");
    assert_eq!(c1.session_id(), "s1");
    assert_eq!(
        engine.get_context("s1").map(|c| c.context_id()),
        Some("ctx")
    );
    assert_eq!(
        engine.get_context("s2").map(|c| c.session_id()),
        Some("s2")
    );
    assert!(engine.get_context("unknown").is_none());
}

#[test]
fn model_context_uses_default_id_and_explicit_id_is_kept() {
    let mut engine = new_engine();
    let ctx = engine.create_context("default-session");
    assert_eq!(ctx.context_id(), "default_context_id");
    assert_eq!(ctx.session_id(), "default-session");

    // Rust stores context_id verbatim; Java's dot -> underscore normalization
    // belongs to the JNI multi-context bridge, not core ModelContext.
    let mut named = ModelContext::new("s", 10);
    named.set_context_id("my.ctx.id");
    assert_eq!(named.context_id(), "my.ctx.id");
}

#[test]
fn history_messages_seed_context() {
    let mut engine = new_engine();
    let mut ctx = engine.create_context("history-s");
    ctx.set_messages(vec![user_message("u1"), assistant_message("a1")]);

    assert_eq!(ProcessorContext::size(&ctx), 2);
    assert_eq!(roles(ctx.get_messages()), vec!["user", "assistant"]);
}

#[tokio::test]
async fn add_get_set_pop_and_clear_messages() {
    let mut engine = new_engine();
    let mut ctx = engine.create_context("msg-s");

    assert_eq!(ProcessorContext::size(&ctx), 0);
    let after_add = ctx
        .add_messages(vec![
            user_message("u1"),
            assistant_message("a1"),
            tool_message("t1", "call_1", "search"),
        ])
        .await;
    assert_eq!(after_add.len(), 3);
    assert_eq!(ProcessorContext::size(&ctx), 3);
    assert_eq!(
        roles(ctx.get_messages()),
        vec!["user", "assistant", "tool"]
    );
    assert_eq!(ctx.get_messages_with(Some(2), true).len(), 2);
    assert_eq!(ctx.get_messages_with(Some(1), false).len(), 1);

    let popped = ctx.pop_messages(1, true);
    assert_eq!(popped.len(), 1);
    assert_eq!(ProcessorContext::size(&ctx), 2);

    ctx.set_messages(vec![user_message("replacement")]);
    assert_eq!(ProcessorContext::size(&ctx), 1);
    assert_eq!(ctx.get_messages()[0].content_str(), "replacement");

    ctx.clear_messages();
    assert_eq!(ProcessorContext::size(&ctx), 0);
}

#[tokio::test]
async fn zero_message_sizes_are_empty_and_no_ops() {
    let mut engine = new_engine();
    let mut ctx = engine.create_context("zero-s");
    ctx.add_messages(vec![user_message("u1")]).await;

    assert!(ctx.get_messages_with(Some(0), true).is_empty());
    assert!(ctx.pop_messages(0, true).is_empty());
    assert_eq!(ProcessorContext::size(&ctx), 1);
    assert_eq!(ctx.get_messages_with(None, true).len(), 1);
}

#[test]
fn clear_context_removes_only_the_target_session() {
    let mut engine = new_engine();
    let _c1 = engine.create_context("s1");
    let _c2 = engine.create_context("s2");

    engine.clear_context("s1");
    assert!(engine.get_context("s1").is_none());
    assert!(engine.get_context("s2").is_some());

    engine.clear_context("missing");
    assert!(engine.get_context("s2").is_some());
}

#[tokio::test]
async fn context_window_stats_and_metadata_are_available() {
    let mut engine = new_engine();
    let mut ctx = engine.create_context("stats-s");
    ctx.add_messages(vec![
        user_message("u1"),
        assistant_message("a1"),
        tool_message("t1", "call_1", "search"),
    ])
    .await;

    let mut kwargs = HashMap::new();
    let window: ContextWindow = ctx
        .get_context_window(vec![system_message("sys")], vec![], Some(10), Some(5), &mut kwargs)
        .await;
    let messages = window.get_messages();
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0].role, "system");
    assert_eq!(window.statistic.total_messages, 4);
    assert_eq!(window.statistic.system_messages, 1);
    assert_eq!(window.statistic.user_messages, 1);
    assert_eq!(window.statistic.assistant_messages, 1);
    assert_eq!(window.statistic.tool_messages, 1);
    assert_eq!(kwargs.get("window_size"), Some(&json!(10)));

    assert!(ctx.token_counter().is_some());
    assert_eq!(ctx.context_id(), "default_context_id");
    assert_eq!(ctx.session_id(), "stats-s");
}

#[tokio::test]
#[should_panic(expected = "window size should be larger than 0")]
async fn context_window_rejects_zero_window_size() {
    let mut engine = new_engine();
    let mut ctx = engine.create_context("bad-window");
    let mut kwargs = HashMap::new();
    let _ = ctx
        .get_context_window(vec![], vec![], Some(0), Some(1), &mut kwargs)
        .await;
}

#[tokio::test]
#[should_panic(expected = "dialogue round should be larger than 0")]
async fn context_window_rejects_zero_dialogue_round() {
    let mut engine = new_engine();
    let mut ctx = engine.create_context("bad-round");
    let mut kwargs = HashMap::new();
    let _ = ctx
        .get_context_window(vec![], vec![], Some(10), Some(0), &mut kwargs)
        .await;
}
