//! 迁移自 `stream/StreamOutputTest.java` + `stream/StreamOutputFullTest.java`。
//!
//! 使用 `openjiuwen_core::session::stream_emitter`（StreamEmitter / StreamWriterManager /
//! StreamWriter）与 `openjiuwen_core::session::stream`（StreamMode / OutputSchema /
//! TraceSchema / CustomSchema）的真实 API。

use serde_json::{Map, json};

use openjiuwen_core::session::stream::{CustomSchema, OutputSchema, StreamMode, TraceSchema};
use openjiuwen_core::session::stream_emitter::{StreamEmitter, StreamWriterManager};

// ---- Custom / Output / Trace writer · producer/consumer ----

#[tokio::test]
async fn stream_output_with_custom_writer() {
    let mgr = StreamWriterManager::default_manager();
    let w = mgr.get_custom_writer().expect("custom writer");
    w.write_value(json!({"name": "Alice", "age": 30})).await.unwrap();
    w.write_value(json!({"name": "Bob", "age": 25})).await.unwrap();
    w.write_value(json!({"name": "Charlie", "age": 35})).await.unwrap();
    mgr.get_stream_emitter().close().await;
    let collected = mgr.collect_stream_output().await;
    assert_eq!(collected.len(), 3);
}

#[tokio::test]
async fn stream_output_with_output_writer() {
    let mgr = StreamWriterManager::default_manager();
    let w = mgr.get_output_writer().expect("output writer");
    w.write(OutputSchema::new("nodeA", 1, json!("nodeA_stream"))).await.unwrap();
    w.write(OutputSchema::new("nodeB", 1, json!("nodeB_stream"))).await.unwrap();
    w.write(OutputSchema::new("nodeC", 1, json!("nodeC_stream"))).await.unwrap();
    mgr.get_stream_emitter().close().await;
    let collected = mgr.collect_stream_output().await;
    assert_eq!(collected.len(), 3);
    assert_eq!(collected[0].type_, "nodeA");
    assert_eq!(collected[0].index, 1);
    assert_eq!(collected[0].payload, json!("nodeA_stream"));
}

#[tokio::test]
async fn stream_output_with_trace_writer() {
    let mgr = StreamWriterManager::default_manager();
    let w = mgr.get_trace_writer().expect("trace writer");
    w.write_value(json!({"type": "on_chain_start", "payload": "nodeA_start"})).await.unwrap();
    w.write_value(json!({"type": "on_chain_end", "payload": "nodeA_end"})).await.unwrap();
    w.write_value(json!({"type": "on_chain_error", "payload": "nodeA_error"})).await.unwrap();
    mgr.get_stream_emitter().close().await;
    let collected = mgr.collect_stream_output().await;
    assert_eq!(collected.len(), 3);
}

#[tokio::test]
async fn collect_stream_output_collects_all_items() {
    let mgr = StreamWriterManager::default_manager();
    let w = mgr.get_custom_writer().unwrap();
    w.write_value(json!({"key": "value1"})).await.unwrap();
    w.write_value(json!({"key": "value2"})).await.unwrap();
    mgr.get_stream_emitter().close().await;
    let result = mgr.collect_stream_output().await;
    assert_eq!(result.len(), 2);
}

// ---- StreamEmitter ----

#[tokio::test]
async fn emitter_cannot_emit_after_close() {
    let (emitter, _rx) = StreamEmitter::new();
    assert!(!emitter.is_closed());
    emitter.close().await;
    assert!(emitter.is_closed());
    assert!(emitter.emit(OutputSchema::answer("data")).await.is_err());
}

#[tokio::test]
async fn double_close_is_idempotent() {
    let (emitter, _rx) = StreamEmitter::new();
    emitter.close().await;
    emitter.close().await;
    assert!(emitter.is_closed());
}

#[tokio::test]
async fn emit_sends_data_to_queue() {
    let (emitter, mut rx) = StreamEmitter::new();
    emitter.emit(OutputSchema::answer("test-data")).await.unwrap();
    let frame = rx.recv().await.expect("frame");
    assert_eq!(frame.payload["output"], "test-data");
}

#[tokio::test]
async fn writer_discards_or_rejects_data_if_emitter_closed() {
    // Java: write to a closed emitter is tolerated (no-op). Rust returns an
    // error (the mpsc channel is closed) — asserted here as the documented
    // divergence.
    let mgr = StreamWriterManager::new(Some(vec![StreamMode::Custom]));
    mgr.get_stream_emitter().close().await;
    let w = mgr.get_custom_writer().unwrap();
    assert!(w.write_value(json!({"key": "discarded"})).await.is_err());
}

// ---- StreamWriterManager ----

#[tokio::test]
async fn get_default_writers_non_null() {
    let mgr = StreamWriterManager::default_manager();
    assert!(mgr.get_output_writer().is_some());
    assert!(mgr.get_trace_writer().is_some());
    assert!(mgr.get_custom_writer().is_some());
}

#[tokio::test]
async fn remove_default_writer_throws() {
    let mgr = StreamWriterManager::default_manager();
    assert!(mgr.remove_writer(StreamMode::Output).is_err());
    assert!(mgr.remove_writer(StreamMode::Trace).is_err());
    assert!(mgr.remove_writer(StreamMode::Custom).is_err());
}

#[tokio::test]
async fn stream_iterator_yields_items_incrementally() {
    let mgr = StreamWriterManager::default_manager();
    let w = mgr.get_custom_writer().unwrap();
    w.write_value(json!({"key": "value1"})).await.unwrap();
    w.write_value(json!({"key": "value2"})).await.unwrap();
    mgr.get_stream_emitter().close().await;
    let mut it = mgr.stream_iterator();
    let mut received = 0;
    while let Some(frame) = it.next().await.unwrap() {
        if frame.type_ == "end_frame" {
            break;
        }
        received += 1;
    }
    assert_eq!(received, 2);
}

// ---- StreamWriter validation ----

#[tokio::test]
async fn write_null_throws_error() {
    let mgr = StreamWriterManager::default_manager();
    let w = mgr.get_custom_writer().unwrap();
    let err = w.write_value(serde_json::Value::Null).await.unwrap_err();
    assert_eq!(err.status(), openjiuwen_core::common::exception::StatusCode::StreamWriterWriteStreamValidationError);
}

#[tokio::test]
async fn write_accepts_schema_instance_directly() {
    let mgr = StreamWriterManager::default_manager();
    let mut m = Map::new();
    m.insert("key".into(), json!("direct"));
    let schema = CustomSchema::from_map(m).into_output();
    mgr.get_custom_writer().unwrap().write(schema).await.unwrap();
    mgr.get_stream_emitter().close().await;
    let collected = mgr.collect_stream_output().await;
    assert_eq!(collected.len(), 1);
}

// ---- Stream schemas ----

#[test]
fn custom_schema_properties() {
    let mut m = Map::new();
    m.insert("name".into(), json!("Alice"));
    m.insert("age".into(), json!(30));
    let schema = CustomSchema::from_map(m);
    assert_eq!(schema.get("name"), Some(&json!("Alice")));
    assert_eq!(schema.get("age"), Some(&json!(30)));
    assert_eq!(schema.get("non_existent"), None);
}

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
// 无法直接对照迁移 → 跳过，仅保留 emitter close 后的 `get_stream_queue().is_closed()`
// 语义（见 `emitter_cannot_emit_after_close`）。