//! 迁移自 `stream/StreamOutputTest.java`（schema 纯函数部分）。
//!
//! 覆盖 `openjiuwen_core::session::{OutputSchema, StreamMode, TraceSchema}` 门面项。
//! 原 writer/emitter/manager 用例已随 session 子模块收 `pub(crate)` 挪入 crate 内部
//! （`stream_emitter::migrate_tests` / `stream::migrate_tests`）。

use serde_json::{Map, json};

use openjiuwen_core::session::{OutputSchema, StreamMode, TraceSchema};

#[test]
fn output_schema_from_map() {
    let mut m = Map::new();
    m.insert("type".into(), json!("test_type"));
    m.insert("index".into(), json!(5));
    m.insert("payload".into(), json!("test_payload"));
    let schema = OutputSchema::from_map(&m);
    assert_eq!(schema.type_, "test_type");
    assert_eq!(schema.index, 5);
    assert_eq!(schema.payload, json!("test_payload"));
}

#[test]
fn trace_schema_from_map() {
    let mut m = Map::new();
    m.insert("type".into(), json!("on_chain_start"));
    m.insert("payload".into(), json!("test_payload"));
    let schema = TraceSchema::from_map(&m).expect("from_map");
    assert_eq!(schema.type_(), "on_chain_start");
    assert_eq!(schema.payload(), &json!("test_payload"));
}

#[test]
fn stream_mode_enum_values() {
    assert_eq!(StreamMode::Output.mode(), "output");
    assert_eq!(StreamMode::Trace.mode(), "trace");
    assert_eq!(StreamMode::Custom.mode(), "custom");
}

// 注：Java 的 `AsyncStreamQueue` 独立测试（send/receive/超时/有界队列）依赖
// Java 队列的同步 `receive(timeout)` 语义；Rust 的 `AsyncStreamQueue` 绑定了
// emitter 的 mpsc channel（`send`/`try_send`/`send_with_retry`，无阻塞 receive），
// 无法直接对照迁移 → 跳过（详见 crate 内 `stream_emitter::migrate_tests` 注释）。
