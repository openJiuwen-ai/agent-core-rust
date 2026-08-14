//! 迁移自 `pregel/PregelTest.java` 的 `InterruptAndConstantsTests`。
//!
//! Rust 侧 `openjiuwen_core::graph::pregel` 仅下沉了 `Interrupt` / `GraphInterrupt` 与
//! `PregelConstants` 常量；`Pregel` 图执行引擎、`PregelBuilder`、`PregelConfig`、
//! `PregelNode`、各类 `Router`、`Channel` / `ChannelManager`、`TaskExecutorPool` 等
//! 未随图引擎下沉（详见 `mod.rs` 跳过说明）。故仅迁移 Interrupt / 常量相关用例。

use serde_json::json;

use openjiuwen_core::graph::pregel::{GraphInterrupt, Interrupt};
use openjiuwen_core::graph::{
    END, MAX_RECURSIVE_LIMIT, NS_SEPARATOR, NS, PARENT_NS, SESSION_ID, START,
    TASK_STATUS_ERROR, TASK_STATUS_INTERRUPT,
};

// ---- Interrupt / GraphInterrupt（Java PregelTest.testGraphInterrupt） ----

#[test]
fn graph_interrupt_carries_interrupt_value() {
    // Java: Interrupt interrupt = new Interrupt("test_value");
    //       GraphInterrupt gi = new GraphInterrupt(interrupt);
    //       assertEquals("test_value", gi.getValue().getValue());
    let interrupt = Interrupt::new(json!("test_value"));
    let gi = GraphInterrupt::with_value(interrupt);
    assert_eq!(
        gi.value().expect("value present").value(),
        &json!("test_value")
    );
}

// ---- Interrupt toString（Java PregelTest.testInterruptToString） ----

#[test]
fn interrupt_to_string() {
    // Java: Interrupt("hello").toString() not null
    let interrupt = Interrupt::new(json!("hello"));
    let s = format!("{interrupt}");
    assert!(!s.is_empty());
    // Display 形如 "Interrupt{value=...}"
    assert!(s.contains("Interrupt"));
}

// ---- PregelConstants（Java PregelTest.testConstants） ----

#[test]
fn pregel_constants_values() {
    assert_eq!(START, "__start__");
    assert_eq!(END, "__end__");
    assert_eq!(TASK_STATUS_INTERRUPT, "__interrupt__");
    assert_eq!(TASK_STATUS_ERROR, "__error__");
    assert_eq!(NS_SEPARATOR, ":");
    assert_eq!(NS, "ns");
    assert_eq!(PARENT_NS, "parent_ns");
    assert_eq!(SESSION_ID, "session_id");
    assert_eq!(MAX_RECURSIVE_LIMIT, 10000);
}