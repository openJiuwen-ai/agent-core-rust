//! 迁移自 `interaction/InteractiveInputTest.java`。
//!
//! 直接使用 `openjiuwen_core::session::interaction::InteractiveInput` 的真实 API。
//! `InteractionInputFullTest` 的核心契约（setRawInputs 之外的 update 语义）并入本文件。

use serde_json::{Value, json};

use openjiuwen_core::common::exception::StatusCode;
use openjiuwen_core::session::interaction::InteractiveInput;

#[test]
fn invalid_raw_inputs_throws() {
    let err = InteractiveInput::from_raw(Value::Null).unwrap_err();
    assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
    assert!(err.message().contains("value of raw_inputs is none"));
}

#[test]
fn update_with_raw_inputs_throws() {
    let mut ii = InteractiveInput::from_raw(json!("raw")).unwrap();
    let err = ii.update("node1", json!("value")).unwrap_err();
    assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
    assert!(err.message().contains("raw_inputs isExisted, update is invalid"));
}

#[test]
fn default_constructor_allows_update() {
    let mut ii = InteractiveInput::new();
    ii.update("node1", json!("value")).unwrap();
    assert_eq!(ii.user_inputs().get("node1"), Some(&json!("value")));
}

#[test]
fn valid_raw_inputs() {
    let ii = InteractiveInput::from_raw(json!("raw")).unwrap();
    assert_eq!(ii.raw_inputs(), Some(&json!("raw")));
}

#[test]
fn update_null_value_throws() {
    let mut ii = InteractiveInput::new();
    let err = ii.update("node1", Value::Null).unwrap_err();
    assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
    assert!(err.message().contains("value is none or node_id is none"));
}

#[test]
fn multiple_updates_accumulate() {
    let mut ii = InteractiveInput::new();
    ii.update("a", json!(1)).unwrap();
    ii.update("b", json!(2)).unwrap();
    assert_eq!(ii.user_inputs().len(), 2);
    assert_eq!(ii.user_inputs().get("a"), Some(&json!(1)));
    assert_eq!(ii.user_inputs().get("b"), Some(&json!(2)));
}

#[test]
fn update_overwrites_existing() {
    let mut ii = InteractiveInput::new();
    ii.update("comp1", json!("value1")).unwrap();
    ii.update("comp1", json!("value2")).unwrap();
    assert_eq!(ii.user_inputs().len(), 1);
    assert_eq!(ii.user_inputs().get("comp1"), Some(&json!("value2")));
}

// 注：Java 的 `update(null, value)`（null nodeId）在 Rust 中无对应入参形态
// （`update` 只校验 value 是否为 null，不校验 node_id），故该用例不迁移。