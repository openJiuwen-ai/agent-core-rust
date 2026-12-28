//! Migrated from Java `agent-core-contract/.../session/AgentSessionApiContractTest.java`.
//!
//! Rust differences documented in `README.md`:
//! - `pre_run`/`post_run` are async and return `bool` (true = this call did the work).
//! - `post_run` takes a snapshot-builder closure (messages live off-session).
//! - `write_custom_stream` is async and always wraps the payload in an
//!   `OutputSchema` with type `"custom"`.
//! - `SessionState::update_global` replaces top-level keys; it does not deep-merge
//!   nested maps or delete keys on `null`.
//! - `dump_state` returns the global-state map directly (no outer
//!   `global_state`/`agent_state`/`trace_state` wrapper).

use std::collections::HashMap;
use std::sync::Arc;

use openjiuwen_core::session::{AgentSessionApi, StreamMode};
use openjiuwen_core::store::checkpoint::SessionSnapshot;
use serde_json::json;

fn empty_snapshot() -> Arc<dyn Fn() -> SessionSnapshot + Send + Sync> {
    Arc::new(|| SessionSnapshot::from_messages(&[]))
}

#[test]
fn constructor_keeps_id_envs_and_uses_defaults() {
    let mut envs = HashMap::new();
    envs.insert("deviceId".to_string(), json!("dev-1"));

    let session = AgentSessionApi::with_envs(None, Some(&envs));
    assert!(!session.session_id().is_empty());
    assert_eq!(session.get_env("deviceId"), Some(json!("dev-1")));
    assert_eq!(session.get_env("missing"), None);
    assert_eq!(session.get_env_or("missing", json!("fallback")), json!("fallback"));
    assert_eq!(session.get_envs().get("deviceId"), Some(&json!("dev-1")));
    assert!(Arc::ptr_eq(&session.get_inner(), &session.get_inner()));

    let named = AgentSessionApi::create(Some("sid-1"), None, Default::default());
    assert_eq!(named.session_id(), "sid-1");
    assert_eq!(named.get_env("deviceId"), None);

    let with_modes = AgentSessionApi::with_envs_card_modes(
        Some("sid-2"),
        None,
        Default::default(),
        Some(vec![StreamMode::Output, StreamMode::Custom]),
    );
    assert_eq!(with_modes.session_id(), "sid-2");
}

#[test]
fn state_update_replaces_top_level_keys_and_dump_contains_result() {
    let session = AgentSessionApi::with_id(Some("state-s"));
    let mut first = HashMap::new();
    first.insert("result".to_string(), json!({"data": {"a": 1}}));
    session.update_state(first);
    assert_eq!(session.get_state("result"), Some(json!({"data": {"a": 1}})));

    // Rust state update is a top-level map insert, not a deep merge.
    let mut second = HashMap::new();
    second.insert("result".to_string(), json!({"data": {"b": 2}}));
    session.update_state(second);
    assert_eq!(session.get_state("result"), Some(json!({"data": {"b": 2}})));

    let dump = session.dump_state();
    assert!(dump.contains_key("result"));
}

#[tokio::test]
async fn pre_run_post_run_are_idempotent_and_stream_yields_written_items() {
    let session = AgentSessionApi::with_envs_card_modes(
        Some("stream-s"),
        None,
        Default::default(),
        Some(vec![StreamMode::Output, StreamMode::Custom]),
    );
    assert!(session.pre_run(None).await.unwrap());
    assert!(!session.pre_run(None).await.unwrap());

    let mut first = HashMap::new();
    first.insert("seq".to_string(), json!(1));
    session.write_custom_stream(first).await.unwrap();
    let mut second = HashMap::new();
    second.insert("seq".to_string(), json!(2));
    session.write_custom_stream(second).await.unwrap();

    assert!(session.post_run(empty_snapshot()).await.unwrap());
    assert!(!session.post_run(empty_snapshot()).await.unwrap());

    let items = session.collect_stream_output().await;
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| item.type_ == "custom"));
    assert_eq!(items[0].payload["seq"], 1);
    assert_eq!(items[1].payload["seq"], 2);

    session.reset_run_state();
    assert!(!session.is_pre_done());
    assert!(!session.is_post_done());
}

#[tokio::test]
async fn stream_output_delivers_written_items_and_workflow_session_is_created() {
    let session = AgentSessionApi::with_envs_card_modes(
        Some("stream-callback-s"),
        None,
        Default::default(),
        Some(vec![StreamMode::Output, StreamMode::Custom]),
    );
    assert!(session.pre_run(None).await.unwrap());
    let mut third = HashMap::new();
    third.insert("seq".to_string(), json!(3));
    session.write_custom_stream(third).await.unwrap();
    let mut fourth = HashMap::new();
    fourth.insert("seq".to_string(), json!(4));
    session.write_custom_stream(fourth).await.unwrap();
    session.post_run(empty_snapshot()).await.unwrap();

    let received = session.collect_stream_output().await;
    assert_eq!(received.len(), 2);

    let workflow = session.create_workflow_session();
    assert_eq!(workflow.session_id(), "stream-callback-s");
    session.reset_run_state();
}

#[tokio::test]
async fn write_custom_stream_produces_output_schema_when_no_custom_writer() {
    let session = AgentSessionApi::with_envs_card_modes(
        Some("output-schema-s"),
        None,
        Default::default(),
        Some(vec![StreamMode::Output]),
    );
    session.pre_run(None).await.unwrap();
    let mut fifth = HashMap::new();
    fifth.insert("seq".to_string(), json!(5));
    session.write_custom_stream(fifth).await.unwrap();
    session.post_run(empty_snapshot()).await.unwrap();

    let items: Vec<_> = session.collect_stream_output().await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].type_, "custom");
    assert_eq!(items[0].payload["seq"], 5);
    assert!(items[0].payload.as_object().is_some());
}
