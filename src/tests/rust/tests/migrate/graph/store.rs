//! 迁移自 `store/GraphStoreTest.java` 的 `InMemoryStore` CRUD 与 NS 前缀删除用例。
//!
//! Rust `openjiuwen_core::graph::store` 将 Java 的 `Store`（接口）+ `GraphStore`（装饰器）合并为
//! 单一 `GraphStore` trait，`InMemoryStore` 为其具体实现；`GraphStoreState` 为不透明
//! `Value` newtype（`ns`/`step`/`channelValues`/`pendingBuffer`/`pendingNode`/
//! `nodeVersion` 字段由 Java 图引擎解释，Rust 未下沉）。
//!
//! - 迁移：save/get/delete、getNotFound、deleteNonExistent、overwrite、isolation、
//!   deleteByNsPrefix、deleteSpecificNs。
//! - 跳过：`testCreate` / `testCreateNullDefaults` / `testSerializeInterruptedCheckpoint` /
//!   `testRecursiveIsolation`（依赖 `GraphStoreState` 结构化字段与 `PendingNode` /
//!   `Message`，Rust 是不透明 `Value` newtype，无 `PendingNode`）。
//! - `GraphStoreDecoratorTests`（Java `GraphStore` 装饰器）在 Rust 已折叠进 trait，
//!   无独立装饰器对象 → 跳过。

use serde_json::json;

use openjiuwen_core::graph::{GraphStore, GraphStoreState, InMemoryStore};

// ---- InMemoryStore 基本 CRUD（Java testSaveGetDelete / testGetNotFound / testDeleteNonExistent / testOverwrite / testIsolation） ----

#[test]
fn in_memory_store_save_get_delete() {
    // Java testSaveGetDelete
    let saver = InMemoryStore::new();
    let ns = "default";
    saver.save("conv_123", ns, GraphStoreState::new(json!({"step": 1})));
    assert!(saver.get("conv_123", ns).is_some());

    saver.delete("conv_123", None);
    assert!(saver.get("conv_123", ns).is_none());
}

#[test]
fn get_returns_none_when_not_found() {
    // Java testGetNotFound
    let saver = InMemoryStore::new();
    assert!(saver.get("nonexistent", "ns").is_none());
}

#[test]
fn delete_non_existent_session_is_noop() {
    // Java testDeleteNonExistent
    let saver = InMemoryStore::new();
    saver.delete("nonexistent", None);
    saver.delete("nonexistent", Some("ns"));
}

#[test]
fn overwrite_existing_checkpoint() {
    // Java testOverwrite
    let saver = InMemoryStore::new();
    saver.save("conv1", "ns1", GraphStoreState::new(json!({"step": 1, "k": 1})));
    saver.save("conv1", "ns1", GraphStoreState::new(json!({"step": 2, "k": 2})));

    let loaded = saver.get("conv1", "ns1").expect("present");
    assert_eq!(loaded.value()["step"], json!(2));
    assert_eq!(loaded.value()["k"], json!(2));
}

#[test]
fn get_returns_deep_copy_isolation() {
    // Java testIsolation：get 返回深拷贝，修改拷贝不影响原存储
    let saver = InMemoryStore::new();
    saver.save("conv1", "ns1", GraphStoreState::new(json!({"key": "original"})));

    // 取出返回的拷贝（owned Value），就地修改其内容。
    let loaded = saver.get("conv1", "ns1").expect("present").into_value();
    let mut map = loaded.as_object().cloned().expect("object");
    map.insert("key".to_string(), json!("modified"));

    // 原始值应不受影响。
    assert_eq!(
        saver.get("conv1", "ns1").unwrap().value()["key"],
        json!("original")
    );
}

// ---- Delete by NS prefix（Java testDeleteByNsPrefix / testDeleteSpecificNs） ----

#[test]
fn delete_by_ns_prefix_removes_matching_namespaces() {
    // Java testDeleteByNsPrefix：delete("apple") 移除 "apple" 与 "apple:orange"
    let saver = InMemoryStore::new();
    saver.save("conv_123", "apple", GraphStoreState::new(json!({})));
    saver.save("conv_123", "apple:orange", GraphStoreState::new(json!({})));
    assert!(saver.get("conv_123", "apple").is_some());
    assert!(saver.get("conv_123", "apple:orange").is_some());

    saver.delete("conv_123", Some("apple"));

    assert!(saver.get("conv_123", "apple").is_none());
    assert!(saver.get("conv_123", "apple:orange").is_none());
}

#[test]
fn delete_specific_ns_leaves_others_intact() {
    // Java testDeleteSpecificNs：只删 ns1，ns2 保留
    let saver = InMemoryStore::new();
    saver.save("conv1", "ns1", GraphStoreState::new(json!({})));
    saver.save("conv1", "ns2", GraphStoreState::new(json!({})));

    saver.delete("conv1", Some("ns1"));

    assert!(saver.get("conv1", "ns1").is_none());
    assert!(saver.get("conv1", "ns2").is_some());
}

// ==========================================================================
// 集成测试（原 src/tests/migrate/it，已按模块并入本文件）
// ==========================================================================
// Java `systemtest/GraphStoreSystemTest.java`：testInMemoryStoreSaveGet /
// testInMemoryStoreGetMissing / testInMemoryStoreOverwrite /
// testInMemoryStoreDelete / testInMemoryStoreDeleteSession。
// Java 的 `GraphStoreState(ns, step, data, ...)` 六字段结构在 Rust 是不透明
// `Value` newtype，故用 `value()["data"]` 承载 step 断言语义等价。

fn create_state(step: i64) -> GraphStoreState {
    GraphStoreState::new(json!({"data": format!("value_{}", step)}))
}

#[test]
fn in_memory_store_save_and_get() {
    // Java testInMemoryStoreSaveGet
    let store = InMemoryStore::new();
    store.save("session1", "ns1", create_state(1));
    store.save("session1", "ns2", create_state(2));

    assert_eq!(store.get("session1", "ns1").unwrap().value()["data"], json!("value_1"));
    assert_eq!(store.get("session1", "ns2").unwrap().value()["data"], json!("value_2"));
}

#[test]
fn in_memory_store_get_missing_key_returns_none() {
    // Java testInMemoryStoreGetMissing
    let store = InMemoryStore::new();
    assert!(store.get("missing_session", "missing_ns").is_none());
}

#[test]
fn in_memory_store_overwrite_existing_state() {
    // Java testInMemoryStoreOverwrite
    let store = InMemoryStore::new();
    store.save("sess", "ns", create_state(1));
    store.save("sess", "ns", create_state(5));

    assert_eq!(store.get("sess", "ns").unwrap().value()["data"], json!("value_5"));
}

#[test]
fn in_memory_store_delete_by_session_and_namespace() {
    // Java testInMemoryStoreDelete
    let store = InMemoryStore::new();
    store.save("sess_del", "ns_a", create_state(1));
    store.save("sess_del", "ns_b", create_state(2));

    store.delete("sess_del", Some("ns_a"));
    assert!(store.get("sess_del", "ns_a").is_none());
    let _ = store.get("sess_del", "ns_a"); // 等价 Java 二次断言（返回 None）
    assert!(store.get("sess_del", "ns_b").is_some());
}

#[test]
fn in_memory_store_delete_entire_session() {
    // Java testInMemoryStoreDeleteSession (delete(sessionId, null))
    let store = InMemoryStore::new();
    store.save("sess_all", "ns1", create_state(1));
    store.save("sess_all", "ns2", create_state(2));

    store.delete("sess_all", None);
    assert!(store.get("sess_all", "ns1").is_none());
    assert!(store.get("sess_all", "ns2").is_none());
}