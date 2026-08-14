//! 迁移自 Java `singleagent/legacy/config/ConstrainConfigValidationTest.java`。
//!
//! Java 用 `IllegalArgumentException` 拒绝 0 值；Rust 的 `ConstrainConfig` 在 0 值时
//! `panic!`（消息与 Java Pydantic 校验消息一致），因此用 `#[should_panic]` 断言。

use openjiuwen_core::single_agent::legacy::config::ConstrainConfig;

#[test]
#[should_panic(expected = "Input should be greater than 0")]
fn builder_rejects_zero_reserved_max_chat_rounds() {
    // Java `builderRejectsZeroReservedMaxChatRounds`。
    let _ = ConstrainConfig::new(Some(0), None);
}

#[test]
#[should_panic(expected = "Input should be greater than 0")]
fn builder_rejects_zero_max_iteration() {
    // Java `builderRejectsZeroMaxIteration`。
    let _ = ConstrainConfig::new(None, Some(0));
}

#[test]
#[should_panic(expected = "Input should be greater than 0")]
fn setter_rejects_zero_reserved_max_chat_rounds() {
    // Java `settersRejectZeroValues`（reservedMaxChatRounds）。
    let mut config = ConstrainConfig::default();
    config.set_reserved_max_chat_rounds(0);
}

#[test]
#[should_panic(expected = "Input should be greater than 0")]
fn setter_rejects_zero_max_iteration() {
    // Java `settersRejectZeroValues`（maxIteration）。
    let mut config = ConstrainConfig::default();
    config.set_max_iteration(0);
}

#[test]
fn defaults_remain_python_compatible() {
    // Java `defaultsRemainPythonCompatible`。
    let config = ConstrainConfig::default();
    assert_eq!(
        config.reserved_max_chat_rounds,
        ConstrainConfig::DEFAULT_RESERVED_MAX_CHAT_ROUNDS
    );
    assert_eq!(config.max_iteration, ConstrainConfig::DEFAULT_MAX_ITERATION);
}

#[test]
fn positive_values_accepted() {
    let config = ConstrainConfig::new(Some(20), Some(3));
    assert_eq!(config.reserved_max_chat_rounds, 20);
    assert_eq!(config.max_iteration, 3);
}

// ==========================================================================
// 集成测试（原 src/tests/migrate/it，已按模块并入本文件）
// ==========================================================================
// Java `application/schema/ConstrainConfigValidationTest.java`：与上方同源，
// 但因函数名与既有用例相同，此处以 `it_` 前缀命名并入，保留集成视角复述。
// - builderRejectsZeroReservedMaxChatRounds / builderRejectsZeroMaxIteration
// - defaultsRemainPythonCompatible

#[test]
#[should_panic(expected = "Input should be greater than 0")]
fn it_builder_rejects_zero_reserved_max_chat_rounds() {
    // Java builderRejectsZeroReservedMaxChatRounds
    let _ = ConstrainConfig::new(Some(0), None);
}

#[test]
#[should_panic(expected = "Input should be greater than 0")]
fn it_builder_rejects_zero_max_iteration() {
    // Java builderRejectsZeroMaxIteration
    let _ = ConstrainConfig::new(None, Some(0));
}

#[test]
fn it_defaults_remain_python_compatible() {
    // Java defaultsRemainPythonCompatible
    let config = ConstrainConfig::default();
    assert_eq!(config.reserved_max_chat_rounds, ConstrainConfig::DEFAULT_RESERVED_MAX_CHAT_ROUNDS);
    assert_eq!(config.max_iteration, ConstrainConfig::DEFAULT_MAX_ITERATION);
    assert_eq!(config.reserved_max_chat_rounds, 10);
    assert_eq!(config.max_iteration, 5);
}