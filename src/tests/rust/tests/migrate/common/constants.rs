//! 迁移自 `CommonModuleSystemTest.java` 的 ConstantsTests（`ControllerType` /
//! `TaskType` 枚举值）。原为 src/tests/migrate/it 集成测试，按模块并入本文件。
//!
//! Java 用 `ControllerType.valueOf("REACT_CONTROLLER")` 断言枚举存在；Rust 用
//! `value()` 断言小写值映射（`ControllerType` / `TaskType` 生产实现位于
//! `openjiuwen_core::common::constants`）。

use openjiuwen_core::common::constants::{ControllerType, TaskType};

#[test]
fn controller_type_enum_values() {
    // Java testControllerType
    assert_eq!(ControllerType::ReactController.value(), "react");
    assert_eq!(ControllerType::WorkflowController.value(), "workflow");
    assert_ne!(ControllerType::ReactController, ControllerType::WorkflowController);
}

#[test]
fn task_type_enum_values() {
    // Java testTaskType
    assert_eq!(TaskType::Plugin.value(), "plugin");
    assert_eq!(TaskType::Workflow.value(), "workflow");
    assert_eq!(TaskType::Mcp.value(), "mcp");
    assert_eq!(TaskType::from_value("mcp"), TaskType::Mcp);
}