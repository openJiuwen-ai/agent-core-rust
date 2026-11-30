//! 迁移自 `logging/LogManagerTest.java`（可对照的子集）。
//!
//! Rust 侧对应 `openjiuwen_core::common::logging`。Rust 的 `LogManager` 是简化门面
//! （`Logger` / `Loggers` / `LogManager` / `LogLevel`），无 `registerLogger` /
//! `setDefaultLoggerFactory` / `getAllLoggers` / `reconfigure` / `LoggingUtils`，
//! 这些部分跳过（见 `mod.rs`）。`StructuredLogEventTest` 因无结构化事件 API 整类跳过。

use openjiuwen_core::common::logging::{LogLevel, Loggers, LogManager};

#[test]
fn log_level_from_int_mapping() {
    assert_eq!(LogLevel::from_int(50), LogLevel::Error);
    assert_eq!(LogLevel::from_int(40), LogLevel::Warn);
    assert_eq!(LogLevel::from_int(20), LogLevel::Info);
    assert_eq!(LogLevel::from_int(10), LogLevel::Debug);
}

#[test]
fn loggers_have_named_targets() {
    assert_eq!(Loggers::common().target(), "openjiuwen.common");
    assert_eq!(Loggers::agent().target(), "openjiuwen.agent");
    assert_eq!(Loggers::llm().target(), "openjiuwen.llm");
    assert_eq!(
        Loggers::context_engine().target(),
        "openjiuwen.context_engine"
    );
}

#[test]
fn log_manager_get_logger_creates_on_demand() {
    let l = LogManager::get_logger("new_type_test");
    assert_eq!(l.target(), "openjiuwen.new_type_test");
}

#[test]
fn log_manager_initialize_is_idempotent() {
    LogManager::initialize();
    LogManager::initialize(); // 不得 panic
}

#[test]
fn logger_all_level_methods_do_not_panic() {
    LogManager::initialize();
    let l = Loggers::agent();
    l.debug("Debug level message");
    l.info("Info level message");
    l.warning("Warning level message");
    l.error("Error level message");
    l.critical("Critical level message");
    l.log(LogLevel::Info, "dynamic level");
}

#[test]
fn logger_exception_records_message() {
    let l = Loggers::tool();
    let err = std::io::Error::new(std::io::ErrorKind::Other, "Test exception");
    l.exception("Exception occurred", &err);
}

#[test]
fn logger_config_is_accessible() {
    let l = Loggers::common();
    let cfg = l.config();
    assert_eq!(cfg["target"], "openjiuwen.common");
}