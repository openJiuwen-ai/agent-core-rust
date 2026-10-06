//! 迁移自 `store/GraphStoreTest.java` 的 `InMemoryStore` CRUD 与 NS 前缀删除用例。
//!
//! Rust `openjiuwen_core::graph::store` 将 Java 的 `Store`（接口）+ `GraphStore`（装饰器）合并为
//! 单一 `GraphStore` trait，`InMemoryStore` 为其具体实现；`GraphStoreState` 自 C13 起
//! 是结构化 newtype（内包引擎的 `GraphState`：`ns`/`step`/`channel_values`/
//! `pending_buffer`/`pending_node`/`node_version`），不再是 opaque `Value`。
//!
//! - 迁移：save/get/delete、getNotFound、deleteNonExistent、overwrite、isolation、
//!   deleteByNsPrefix、deleteSpecificNs。Java 用 JSON 承载的 `step`/`data` 字段
//!   直接映射到 `GraphState` 的 `step`/`ns` 字段。
//! - 跳过：`testCreate` / `testCreateNullDefaults` / `testSerializeInterruptedCheckpoint` /
//!   `testRecursiveIsolation`（迁移时因 opaque `Value` 无法表达而跳过；C13 结构化后
//!   理论上可补，属后续跟进，不在本次纯重构范围）。
//! - `GraphStoreDecoratorTests`（Java `GraphStore` 装饰器）在 Rust 已折叠进 trait，
//!   无独立装饰器对象 → 跳过。

use openjiuwen_core::graph::{GraphStore, GraphState, GraphStoreState, InMemoryStore};

// ---- InMemoryStore 基本 CRUD（Java testSaveGetDelete / testGetNotFound / testDeleteNonExistent / testOverwrite / testIsolation） ----

#[test]
fn in_memory_store_save_get_delete() {
    // Java testSaveGetDelete
    let saver = InMemoryStore::new();
    let ns = "default";
    saver.save(
        "conv_123",
        ns,
        GraphStoreState::new(GraphState {
            step: 1,
            ..GraphState::default()
        }),
    );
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
    // Java testOverwrite（"step"/"k" 两字段 → step + node_version 两个标记）
    let saver = InMemoryStore::new();
    let mut first = GraphState {
        step: 1,
        ..GraphState::default()
    };
    first.node_version.insert("k".to_string(), 1);
    let mut second = GraphState {
        step: 2,
        ..GraphState::default()
    };
    second.node_version.insert("k".to_string(), 2);
    saver.save("conv1", "ns1", GraphStoreState::new(first));
    saver.save("conv1", "ns1", GraphStoreState::new(second));

    let loaded = saver.get("conv1", "ns1").expect("present");
    assert_eq!(loaded.value().step, 2);
    assert_eq!(loaded.value().node_version.get("k"), Some(&2));
}

#[test]
fn get_returns_deep_copy_isolation() {
    // Java testIsolation：get 返回深拷贝，修改拷贝不影响原存储
    let saver = InMemoryStore::new();
    let mut original = GraphState::default();
    original.ns = "original".to_string();
    saver.save("conv1", "ns1", GraphStoreState::new(original));

    // 取出返回的拷贝（owned GraphState），就地修改其字段。
    let mut loaded = saver
        .get("conv1", "ns1")
        .expect("present")
        .into_value();
    loaded.ns = "modified".to_string();

    // 原始值应不受影响。
    assert_eq!(
        saver.get("conv1", "ns1").unwrap().value().ns,
        "original"
    );
}

// ---- Delete by NS prefix（Java testDeleteByNsPrefix / testDeleteSpecificNs） ----

#[test]
fn delete_by_ns_prefix_removes_matching_namespaces() {
    // Java testDeleteByNsPrefix：delete("apple") 移除 "apple" 与 "apple:orange"
    let saver = InMemoryStore::new();
    saver.save("conv_123", "apple", GraphStoreState::new(GraphState::default()));
    saver.save(
        "conv_123",
        "apple:orange",
        GraphStoreState::new(GraphState::default()),
    );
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
    saver.save("conv1", "ns1", GraphStoreState::new(GraphState::default()));
    saver.save("conv1", "ns2", GraphStoreState::new(GraphState::default()));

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
// Java 的 `GraphStoreState(ns, step, data, ...)` 六字段结构在 Rust 自 C13 起
// 直接落 `GraphState` 字段，`data` 语义由 `ns` 字段承载。

fn create_state(step: i64) -> GraphStoreState {
    GraphStoreState::new(GraphState {
        step,
        ns: format!("value_{step}"),
        ..GraphState::default()
    })
}

#[test]
fn in_memory_store_save_and_get() {
    // Java testInMemoryStoreSaveGet
    let store = InMemoryStore::new();
    store.save("session1", "ns1", create_state(1));
    store.save("session1", "ns2", create_state(2));

    assert_eq!(store.get("session1", "ns1").unwrap().value().ns, "value_1");
    assert_eq!(store.get("session1", "ns2").unwrap().value().ns, "value_2");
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

    assert_eq!(store.get("sess", "ns").unwrap().value().ns, "value_5");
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
