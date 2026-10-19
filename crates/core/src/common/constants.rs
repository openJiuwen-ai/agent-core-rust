//! Global constants used across the agent-core framework.
//!
//! Mirrors Java `com.openjiuwen.core.common.constants.Constant`.
//! Utility class - no instantiation.

use serde::{Deserialize, Serialize};

// ======================== Task Type ========================

/// Task type enumeration. Mirrors Java
/// `com.openjiuwen.core.common.constants.TaskType`.
///
/// Defines the supported task types for agent execution. Each variant carries
/// a lowercase string `value` (Java's `getValue()`); `from_value` parses a
/// string back into the enum, falling back to [`TaskType::Undefined`] on
/// mismatch (Java `fromValue` semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskType {
    Plugin,
    Workflow,
    Mcp,
    Undefined,
}

impl TaskType {
    /// Lowercase string value (Java `getValue()`).
    pub fn value(&self) -> &'static str {
        match self {
            TaskType::Plugin => "plugin",
            TaskType::Workflow => "workflow",
            TaskType::Mcp => "mcp",
            TaskType::Undefined => "undefined",
        }
    }

    /// Parse a string into a [`TaskType`]; returns [`TaskType::Undefined`] when
    /// no variant matches (Java `fromValue` fallback).
    pub fn from_value(value: &str) -> Self {
        match value {
            "plugin" => TaskType::Plugin,
            "workflow" => TaskType::Workflow,
            "mcp" => TaskType::Mcp,
            _ => TaskType::Undefined,
        }
    }
}

impl Default for TaskType {
    fn default() -> Self {
        TaskType::Undefined
    }
}

impl std::fmt::Display for TaskType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

// ======================== Controller Type ========================

/// Controller type enumeration. Mirrors Java
/// `com.openjiuwen.core.common.constants.ControllerType`.
///
/// Identifies the controller strategy an agent uses. Each variant carries a
/// lowercase string `value` (Java's `getValue()` / `@JsonValue`); `from_value`
/// parses a string back, falling back to [`ControllerType::Undefined`] on
/// mismatch (Java `fromValue` / `@JsonCreator` semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControllerType {
    #[serde(rename = "react")]
    ReactController,
    #[serde(rename = "workflow")]
    WorkflowController,
    #[serde(rename = "undefined")]
    Undefined,
}

impl ControllerType {
    /// Lowercase string value (Java `getValue()`).
    pub fn value(&self) -> &'static str {
        match self {
            ControllerType::ReactController => "react",
            ControllerType::WorkflowController => "workflow",
            ControllerType::Undefined => "undefined",
        }
    }

    /// Parse a string into a [`ControllerType`]; returns
    /// [`ControllerType::Undefined`] when no variant matches (Java `fromValue`
    /// fallback).
    pub fn from_value(value: &str) -> Self {
        match value {
            "react" => ControllerType::ReactController,
            "workflow" => ControllerType::WorkflowController,
            _ => ControllerType::Undefined,
        }
    }
}

impl Default for ControllerType {
    fn default() -> Self {
        ControllerType::Undefined
    }
}

impl std::fmt::Display for ControllerType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

// ======================== IR Fields ========================

/// IR userFields key
pub const USER_FIELDS: &str = "userFields";

pub const QUERY: &str = "query";

/// IR systemFields key
pub const SYSTEM_FIELDS: &str = "systemFields";

// ======================== Workflow ========================

/// Workflow interaction marker
pub const INTERACTION: &str = "__interaction__";

/// Dynamic interaction input raised by nodes
pub const INTERACTIVE_INPUT: &str = "__interactive_input__";

pub const INPUTS_KEY: &str = "inputs";

pub const CONFIG_KEY: &str = "config";

pub const END_FRAME: &str = "all streaming outputs finish";

pub const END_NODE_STREAM: &str = "end node stream";

pub const LOOP_ID: &str = "__sys_loop_id";

pub const INDEX: &str = "index";

pub const FINISH_INDEX: &str = "finish_index";

// ======================== Safe Limit Constants ========================

/// Maximum collection size for safety
pub const MAX_COLLECTION_SIZE: u32 = 100_000;

/// Maximum expression length for safety
pub const MAX_EXPRESSION_LENGTH: u32 = 5_000;

/// Maximum AST depth for safety
pub const MAX_AST_DEPTH: u32 = 50;

/// Nested loop depth limit
pub const NESTED_LOOP_DEPTH: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_type_value_and_from_value_roundtrip() {
        assert_eq!(ControllerType::ReactController.value(), "react");
        assert_eq!(ControllerType::WorkflowController.value(), "workflow");
        assert_eq!(ControllerType::Undefined.value(), "undefined");
        assert_eq!(
            ControllerType::from_value("react"),
            ControllerType::ReactController
        );
        assert_eq!(
            ControllerType::from_value("workflow"),
            ControllerType::WorkflowController
        );
        // Unknown -> Undefined (java fromValue fallback).
        assert_eq!(
            ControllerType::from_value("nope"),
            ControllerType::Undefined
        );
        assert_eq!(ControllerType::default(), ControllerType::Undefined);
    }

    #[test]
    fn controller_type_serde_uses_string_value() {
        // Java @JsonValue: serializes to the lowercase string value.
        let json = serde_json::to_string(&ControllerType::ReactController).unwrap();
        assert_eq!(json, "\"react\"");
        let parsed: ControllerType = serde_json::from_str("\"workflow\"").unwrap();
        assert_eq!(parsed, ControllerType::WorkflowController);
    }
}

/// 迁移自 `CommonModuleSystemTest.java` 的 ConstantsTests（`ControllerType` /
/// `TaskType` 枚举值）。
///
/// 原位于 `src/tests/rust/tests/migrate/common/constants.rs`（独立测试 crate
/// `openjiuwen-tests`，只能经 `openjiuwen_core::common::constants::…` 公开路径访问）。
/// 2026-10-11（C01 门面收窄）`common::constants` 转 `pub(crate)` 后按既定口径
/// （`src/tests/rust` **不纳入**扫描面 ⇒ 相关用例挪进对应模块内部）内迁至此。
#[cfg(test)]
mod migrate_tests {
    use super::*;

    /// Java testControllerType
    #[test]
    fn controller_type_enum_values() {
        assert_eq!(ControllerType::ReactController.value(), "react");
        assert_eq!(ControllerType::WorkflowController.value(), "workflow");
        assert_ne!(
            ControllerType::ReactController,
            ControllerType::WorkflowController
        );
    }

    /// Java testTaskType
    #[test]
    fn task_type_enum_values() {
        assert_eq!(TaskType::Plugin.value(), "plugin");
        assert_eq!(TaskType::Workflow.value(), "workflow");
        assert_eq!(TaskType::Mcp.value(), "mcp");
        assert_eq!(TaskType::from_value("mcp"), TaskType::Mcp);
    }
}
