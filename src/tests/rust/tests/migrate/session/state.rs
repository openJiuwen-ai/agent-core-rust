//! 迁移自 `state/StateTest.java`（`InMemoryStateLike` / `InMemoryCommitState` /
//! `WorkflowCommitState` / `AgentStateCollection` / `WorkflowStateCollection`）。
//!
//! 直接使用 `openjiuwen_core::session::state_traits` 的真实 API。

use serde_json::{Map, Value, json};

use openjiuwen_core::session::state_traits::{
    AGENT_STATE_KEY, COMP_STATE_KEY, GLOBAL_STATE_KEY, IO_STATE_KEY, TRACE_STATE_KEY,
    WORKFLOW_STATE_KEY, CommitStateLike, ReadableState, RecoverableState, State, StateLike,
};

// ---------- InMemoryStateLike ----------

#[test]
fn in_memory_state_like_default_constructor_empty() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::new();
    assert!(state.get_state().is_empty());
}

#[test]
fn in_memory_state_like_with_initial() {
    let mut initial = Map::new();
    initial.insert("key".to_string(), json!("value"));
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::with_initial(Some(initial));
    assert_eq!(state.get(&json!("key")), Some(json!("value")));
}

#[test]
fn in_memory_state_like_null_initial_empty() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::with_initial(None);
    assert!(state.get_state().is_empty());
}

#[test]
fn in_memory_state_like_update_merges_data() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::new();
    let mut data = Map::new();
    data.insert("a".to_string(), json!(1));
    data.insert("b".to_string(), json!(2));
    state.update(data).unwrap();
    assert_eq!(state.get(&json!("a")), Some(json!(1)));
    assert_eq!(state.get(&json!("b")), Some(json!(2)));
}

#[test]
fn in_memory_state_like_update_merges_nested_maps() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::new();
    let mut nested = Map::new();
    nested.insert("a".to_string(), json!(1));
    let mut data = Map::new();
    data.insert("data".to_string(), Value::Object(nested));
    state.update(data).unwrap();
    let mut upd = Map::new();
    upd.insert("data".to_string(), json!({"b": 2}));
    state.update(upd).unwrap();
    let result = state.get(&json!("data")).unwrap();
    assert_eq!(result["a"], json!(1));
    assert_eq!(result["b"], json!(2));
}

#[test]
fn in_memory_state_like_get_state_is_deep_copy() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::new();
    let mut initial = Map::new();
    initial.insert("key".to_string(), json!("value"));
    state.set_state(initial);
    let mut copy = state.get_state();
    copy.insert("newKey".to_string(), json!("newValue"));
    // Copy mutation must not affect the original state.
    assert_eq!(state.get(&json!("newKey")), None);
}

#[test]
fn in_memory_state_like_get_null_key_returns_none() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::new();
    let mut initial = Map::new();
    initial.insert("key".to_string(), json!("value"));
    state.set_state(initial);
    // `get_by_schema` with a null schema returns None.
    assert_eq!(state.get(&Value::Null), None);
}

#[test]
fn in_memory_state_like_set_state_replaces() {
    let state = openjiuwen_core::session::state_traits::InMemoryStateLike::new();
    let mut old = Map::new();
    old.insert("old".to_string(), json!("value"));
    state.set_state(old);
    let mut new_state = Map::new();
    new_state.insert("new".to_string(), json!("value"));
    state.set_state(new_state);
    assert_eq!(state.get(&json!("old")), None);
    assert_eq!(state.get(&json!("new")), Some(json!("value")));
}

// ---------- InMemoryCommitState ----------

#[test]
fn commit_state_update_by_id_and_commit() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let mut data = Map::new();
    data.insert("key".to_string(), json!("value"));
    cs.update_by_id("node1", data).unwrap();
    // Before commit, state is empty.
    assert_eq!(cs.get(&json!("key")), None);
    cs.commit(Some("node1"));
    assert_eq!(cs.get(&json!("key")), Some(json!("value")));
}

#[test]
fn commit_state_commit_none_commits_all() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let mut d1 = Map::new();
    d1.insert("key1".to_string(), json!("value1"));
    cs.update_by_id("node1", d1).unwrap();
    let mut d2 = Map::new();
    d2.insert("key2".to_string(), json!("value2"));
    cs.update_by_id("node2", d2).unwrap();
    cs.commit(None);
    assert_eq!(cs.get(&json!("key1")), Some(json!("value1")));
    assert_eq!(cs.get(&json!("key2")), Some(json!("value2")));
}

#[test]
fn commit_state_rollback_discards() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let mut data = Map::new();
    data.insert("key".to_string(), json!("value"));
    cs.update_by_id("node1", data).unwrap();
    cs.rollback("node1");
    cs.commit(Some("node1"));
    assert_eq!(cs.get(&json!("key")), None);
}

#[test]
fn commit_state_update_without_node_id_throws() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let err = cs.update(Map::new()).unwrap_err();
    assert!(format!("{err}").contains("must support node_id"));
}

#[test]
fn commit_state_get_updates_returns_pending() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let mut data = Map::new();
    data.insert("key".to_string(), json!("value"));
    cs.update_by_id("node1", data).unwrap();
    let updates = cs.get_updates();
    assert!(!updates.is_empty());
    assert!(updates.contains_key("node1"));
}

#[test]
fn commit_state_get_updates_empty_after_commit() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let mut data = Map::new();
    data.insert("key".to_string(), json!("value"));
    cs.update_by_id("node1", data).unwrap();
    cs.commit(None);
    assert!(cs.get_updates().is_empty());
}

#[test]
fn commit_state_multiple_updates_accumulate() {
    let cs = openjiuwen_core::session::state_traits::InMemoryCommitState::new();
    let mut d1 = Map::new();
    d1.insert("key1".to_string(), json!("value1"));
    cs.update_by_id("node1", d1).unwrap();
    let mut d2 = Map::new();
    d2.insert("key2".to_string(), json!("value2"));
    cs.update_by_id("node1", d2).unwrap();
    cs.commit(Some("node1"));
    assert_eq!(cs.get(&json!("key1")), Some(json!("value1")));
    assert_eq!(cs.get(&json!("key2")), Some(json!("value2")));
}

// ---------- WorkflowCommitState (via InMemoryState factory) ----------

#[test]
fn workflow_commit_state_create_empty() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    // Root node defaults to DEFAULT_NODE_ID.
    assert_eq!(state.node_id(), openjiuwen_core::session::state_traits::DEFAULT_NODE_ID);
    assert_eq!(state.get_state()[GLOBAL_STATE_KEY], json!({}));
}

#[test]
fn workflow_commit_state_commit_all_partitions() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    state.get_global_state().update_by_id("node1", Map::new()).unwrap();
    let mut data = Map::new();
    data.insert("key".to_string(), json!("value"));
    state.get_global_state().update_by_id("node1", data).unwrap();
    state.commit();
    assert_eq!(state.get_global(&json!("key")), Some(json!("value")));
}

#[test]
fn workflow_commit_state_commit_cmp_commits_component() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let node = state.create_node_state_with_default_parent("node1");
    let mut data = Map::new();
    data.insert("k".to_string(), json!("v"));
    node.update(data).unwrap();
    node.commit_cmp();
    // Component state committed for node1 (node's own view).
    assert_eq!(node.get(&json!("k")), Some(json!("v")));
}

#[test]
fn workflow_commit_state_rollback_reverts_pending() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let mut g = Map::new();
    g.insert("key".to_string(), json!("value"));
    state.get_global_state().update_by_id("default", g).unwrap();
    state.rollback();
    state.commit();
    assert_eq!(state.get_global(&json!("key")), None);
}

#[test]
fn workflow_commit_state_get_set_state_round_trip() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let mut g = Map::new();
    g.insert("key".to_string(), json!("value"));
    state.get_global_state().update_by_id("default", g).unwrap();
    state.commit();

    let snapshot = state.get_state();
    assert!(snapshot.contains_key(GLOBAL_STATE_KEY));

    let state2 = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    state2.set_state(snapshot);
    assert_eq!(state2.get_global(&json!("key")), Some(json!("value")));
}

#[test]
fn workflow_commit_state_create_node_state_scoped() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let node = state.create_node_state_with_default_parent("node1");
    assert_eq!(node.node_id(), "node1");
    assert_eq!(node.parent_id(), "");
}

#[test]
fn workflow_commit_state_create_with_initial_global() {
    // Java: InMemoryState.create(null, {globalKey: globalValue}, null, null, null).
    let mut global = Map::new();
    global.insert("globalKey".to_string(), json!("globalValue"));
    let state = openjiuwen_core::session::state_traits::InMemoryState::create(None, Some(global), None, None, None);
    assert_eq!(state.get_global(&json!("globalKey")), Some(json!("globalValue")));
}

#[test]
fn workflow_commit_state_from_map() {
    let mut state_map = Map::new();
    state_map.insert(GLOBAL_STATE_KEY.to_string(), json!({"key": "value"}));
    state_map.insert(IO_STATE_KEY.to_string(), json!({}));
    state_map.insert(COMP_STATE_KEY.to_string(), json!({}));
    state_map.insert(WORKFLOW_STATE_KEY.to_string(), json!({}));
    state_map.insert(TRACE_STATE_KEY.to_string(), json!({}));
    let state = openjiuwen_core::session::state_traits::InMemoryState::from_map(&state_map);
    assert_eq!(state.get_global(&json!("key")), Some(json!("value")));
}

#[test]
fn workflow_commit_state_from_map_null_returns_empty() {
    // Java: fromMap(null) returns an empty-but-non-null state.
    let state = openjiuwen_core::session::state_traits::InMemoryState::from_map(&Map::new());
    assert_eq!(state.get_state()[GLOBAL_STATE_KEY], json!({}));
}

// ---------- AgentStateCollection ----------

#[test]
fn agent_state_collection_default_empty() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    assert_eq!(state.get_global(&json!("any_key")), None);
    assert_eq!(state.get(&json!("any_key")), None);
}

#[test]
fn agent_state_collection_update_global_and_get() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut g = Map::new();
    g.insert("key".to_string(), json!("value"));
    state.update_global(g);
    assert_eq!(state.get_global(&json!("key")), Some(json!("value")));
}

#[test]
fn agent_state_collection_update_and_get_agent() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut a = Map::new();
    a.insert("agent_key".to_string(), json!("agent_value"));
    state.update(a).unwrap();
    assert_eq!(state.get(&json!("agent_key")), Some(json!("agent_value")));
}

#[test]
fn agent_state_collection_get_null_returns_full_agent_state() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut a = Map::new();
    a.insert("key".to_string(), json!("value"));
    state.update(a).unwrap();
    let result = state.get(&Value::Null).unwrap();
    assert!(result.is_object());
    assert_eq!(result["key"], json!("value"));
}

#[test]
fn agent_state_collection_get_global_null_returns_full_global_state() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut g = Map::new();
    g.insert("key".to_string(), json!("value"));
    state.update_global(g);
    let result = state.get_global(&Value::Null).unwrap();
    assert!(result.is_object());
    assert_eq!(result["key"], json!("value"));
}

#[test]
fn agent_state_collection_dump_structure() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut g = Map::new();
    g.insert("gkey".to_string(), json!("gvalue"));
    state.update_global(g);
    let mut a = Map::new();
    a.insert("akey".to_string(), json!("avalue"));
    state.update(a).unwrap();

    let dump = state.dump();
    assert!(dump.contains_key(GLOBAL_STATE_KEY));
    assert!(dump.contains_key(AGENT_STATE_KEY));
    assert!(dump.contains_key(TRACE_STATE_KEY));
    assert_eq!(dump[GLOBAL_STATE_KEY]["gkey"], json!("gvalue"));
}

#[test]
fn agent_state_collection_get_state_contains_partitions() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut g = Map::new();
    g.insert("key".to_string(), json!("value"));
    state.update_global(g);
    let state_map = state.get_state();
    assert!(state_map.contains_key(GLOBAL_STATE_KEY));
}

#[test]
fn agent_state_collection_set_state_restores() {
    let state = openjiuwen_core::session::state_traits::AgentStateCollection::new();
    let mut input = Map::new();
    input.insert(GLOBAL_STATE_KEY.to_string(), json!({"restored": "value"}));
    input.insert(AGENT_STATE_KEY.to_string(), json!({"agent_restored": "value2"}));
    state.set_state(input);
    assert_eq!(state.get_global(&json!("restored")), Some(json!("value")));
    assert_eq!(state.get(&json!("agent_restored")), Some(json!("value2")));
}

// ---------- WorkflowStateCollection ----------

#[test]
fn workflow_state_collection_node_isolation() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let node1 = state.create_node_state_with_default_parent("node1");
    let node2 = state.create_node_state_with_default_parent("node2");

    let mut d1 = Map::new();
    d1.insert("key".to_string(), json!("node1_value"));
    node1.update(d1).unwrap();
    let mut d2 = Map::new();
    d2.insert("key".to_string(), json!("node2_value"));
    node2.update(d2).unwrap();

    state.commit();
    assert_eq!(node1.get(&json!("key")), Some(json!("node1_value")));
    assert_eq!(node2.get(&json!("key")), Some(json!("node2_value")));
}

#[test]
fn workflow_state_collection_global_shared() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let node1 = state.create_node_state_with_default_parent("node1");
    let node2 = state.create_node_state_with_default_parent("node2");

    let mut g = Map::new();
    g.insert("shared".to_string(), json!("value"));
    node1.update_global(g);
    state.commit();

    assert_eq!(node2.get_global(&json!("shared")), Some(json!("value")));
}

#[test]
fn workflow_state_collection_set_and_get_outputs() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let node = state.create_node_state_with_default_parent("node1");
    node.set_outputs(json!({"result": "output_value"}));
    // Commit the ioState updates.
    state.get_io_state().commit(None);

    // After commit, ioState holds node1's outputs nested under "node1".
    let node1_data = state.get_io_state().get(&json!("node1")).unwrap();
    assert!(node1_data.is_object());
    assert_eq!(node1_data["result"], json!("output_value"));
    // get_outputs resolves the same data.
    assert_eq!(node.get_outputs(None).unwrap()["result"], json!("output_value"));
}

#[test]
fn workflow_state_collection_commit_user_inputs() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let mut inputs = Map::new();
    inputs.insert("a".to_string(), json!(1));
    inputs.insert("b".to_string(), json!(2));
    state.commit_user_inputs(inputs);
    assert_eq!(state.get_io_state().get(&json!("a")), Some(json!(1)));
    assert_eq!(state.get_io_state().get(&json!("b")), Some(json!(2)));
}

#[test]
fn workflow_state_collection_dump_contains_all_partitions() {
    let state = openjiuwen_core::session::state_traits::InMemoryState::create_empty();
    let node = state.create_node_state_with_default_parent("node1");
    let dump = node.dump();
    assert!(dump.contains_key(IO_STATE_KEY));
    assert!(dump.contains_key(COMP_STATE_KEY));
    assert!(dump.contains_key(GLOBAL_STATE_KEY));
    assert!(dump.contains_key(WORKFLOW_STATE_KEY));
    assert!(dump.contains_key(TRACE_STATE_KEY));
}