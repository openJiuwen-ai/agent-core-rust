//! engine 模块测试迁移。
//!
//! 迁移自 Java `context/ContextEngineTest.java` → Rust `ContextEngine`
//! （`openjiuwen_core::context_engine::engine`）的可迁移部分。
//!
//! ## 迁移说明 / 差异
//! - Java `createContext(ctxId, session, specs, history, counter)` 元组；Rust
//!   `create_context(session_id)` 单参数（context_id 通过 `set_context_id` 设置，
//!   history 由 `recover_context`/`set_messages` 注入）。迁移用例覆盖
//!   create/get/clear 与处理器注册。
//! - 跳过用例：
//!   - `createContext with null session`：Rust 无 `null` session 概念（session_id
//!     直接传参）。
//!   - `createContext with history`：history 注入在 `recover_context`/`set_messages`
//!     （checkpointer 路径），非本类直译范围。
//!   - `saveContexts`：依赖真实 `Session` + checkpointer，集成级跳过。
//!   - `context_id dots replaced`：Rust `create_context` 不归一化 context_id 中的
//!     点（由 `set_context_id` 由调用方控制），跳过。

use openjiuwen_core::context_engine::context_engine_config::ContextEngineConfig;
use openjiuwen_core::context_engine::engine::{ContextEngine, has_processor, register_processor};
use openjiuwen_core::context_engine::processor::base::ContextProcessor;
use openjiuwen_core::context_engine::schema::ProcessorSpec;
use std::sync::Arc;

struct EchoProc;
impl ContextProcessor for EchoProc {
    fn processor_type(&self) -> &str {
        "EchoProc"
    }
}

#[test]
fn create_context_creates_new_context() {
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    let ctx = engine.create_context("session-1");
    assert_eq!(ctx.session_id(), "session-1");
    assert!(ctx.get_messages().is_empty());
}

#[test]
fn create_context_returns_cached_on_second_call() {
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    let ctx1 = engine.create_context("s1");
    let ctx2 = engine.create_context("s1");
    // Rust 返回 clone（共享 processor 状态），语义上对应缓存命中。
    assert_eq!(ctx1.session_id(), ctx2.session_id());
    assert_eq!(ctx1.context_id(), ctx2.context_id());
}

#[test]
fn get_context_returns_existing() {
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    engine.create_context("s1");
    assert!(engine.get_context("s1").is_some());
}

#[test]
fn get_context_returns_none_for_missing() {
    let engine = ContextEngine::new(ContextEngineConfig::default());
    assert!(engine.get_context("nonexistent").is_none());
}

#[test]
fn clear_context_removes_specific_context() {
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    engine.create_context("s1");
    engine.clear_context("s1");
    assert!(engine.get_context("s1").is_none());
}

#[test]
fn register_processor_and_create_processor_work_together() {
    // 注册表进程级共享，用例并行时用唯一类型名。
    let type_name = "migrate-echo-proc-engine";
    if !has_processor(type_name) {
        register_processor(
            type_name,
            Arc::new(|_cfg| Box::new(EchoProc) as Box<dyn ContextProcessor + Send>),
        );
    }
    assert!(has_processor(type_name));

    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    engine.set_processor_specs(vec![ProcessorSpec::new(type_name, serde_json::Value::Null)]);
    let ctx = engine.create_context("s_proc");
    assert_eq!(ctx.processors().len(), 1);
}