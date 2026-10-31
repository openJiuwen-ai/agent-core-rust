//! 迁移自 `exception/StatusCodeTest.java` 与 `exception/ErrorTest.java`。
//!
//! Rust 侧对应 `openjiuwen_core::common::exception`：`StatusCode` 枚举、`BaseError` 枚举、
//! `build_error*` / `*_error` 工厂、`format_template`、`resolve_exception_class`，
//! 以及 codegen 模板 `StatusCodeTemplate` / `StatusCodeSpec` / `ErrorMessageTemplate`。

use openjiuwen_core::common::exception::{
    build_error, build_error_full, format_template, raise_error, resolve_exception_class,
    runner_terminate, system_error, terminate, validate_error, BaseError, ErrorMessageTemplate,
    ExceptionClass, StatusCode, StatusCodeSpec, StatusCodeTemplate,
};
use serde_json::{json, Value};
use std::collections::HashMap;

// ==========================================================================
// StatusCode enum properties (源码: StatusCodeEnumTests)
// ==========================================================================

#[test]
fn success_has_code_zero_and_errmsg() {
    assert_eq!(StatusCode::Success.code(), 0);
    assert_eq!(StatusCode::Success.errmsg(), "success");
}

#[test]
fn error_has_code_minus_one() {
    assert_eq!(StatusCode::Error.code(), -1);
}

#[test]
fn all_status_code_members_have_non_empty_errmsg() {
    // Java 用 values() 遍历全部枚举；Rust 枚举无 values()，抽查各域代表性变体。
    let samples = [
        StatusCode::Success,
        StatusCode::Error,
        StatusCode::WorkflowExecutionError,
        StatusCode::ComponentToolExecutionError,
        StatusCode::AgentToolExecutionError,
        StatusCode::RunnerTerminationError,
        StatusCode::ToolExecutionError,
        StatusCode::SessionNotFoundError,
        StatusCode::SchemaValidateInvalid,
        StatusCode::GuardrailBlocked,
        StatusCode::ModelCallFailed,
    ];
    for c in samples {
        assert!(
            !c.errmsg().is_empty(),
            "errmsg should not be null for {}",
            c.name()
        );
    }
}

#[test]
fn status_code_code_ranges_are_correct() {
    let workflow = StatusCode::WorkflowExecutionError.code();
    assert!((100000..=100999).contains(&workflow));

    let agent = StatusCode::AgentToolExecutionError.code();
    assert!((120000..=129999).contains(&agent));

    let runner = StatusCode::RunnerTerminationError.code();
    assert!((110000..=110999).contains(&runner));
}

// ==========================================================================
// codegen 模板 (源码: StatusCodeTemplateTests / StatusCodeSpecTests /
//           ErrorMessageTemplateTests)
// ==========================================================================

#[test]
fn codegen_templates_build_and_render() {
    let e = StatusCodeTemplate::new(StatusCode::ModelCallFailed)
        .with("error_msg", Value::String("timeout".into()))
        .build("call failed");
    assert!(matches!(e, BaseError::Execution { .. }));
    assert_eq!(e.message(), "call failed");

    let rendered = ErrorMessageTemplate::new(StatusCode::ModelCallFailed)
        .with("error_msg", Value::String("boom".into()))
        .render();
    assert!(rendered.contains("boom") || rendered.contains("missing"));

    let spec = StatusCodeSpec::from(StatusCode::Success);
    assert_eq!(spec.code, 0);
    assert_eq!(spec.name, "SUCCESS");
    assert!(!spec.errmsg.is_empty());
}

// ==========================================================================
// build_error / raise_error (源码: ErrorTest.testBuildError*)
// ==========================================================================

#[test]
fn build_error_returns_instance_with_code_and_details() {
    let details = json!({"tool": "xyz"});
    let e = build_error_full(
        StatusCode::AgentToolExecutionError,
        "failed",
        HashMap::new(),
        Some(details.clone()),
    );
    assert_eq!(e.code(), StatusCode::AgentToolExecutionError.code());
    assert_eq!(e.details(), Some(&details));
}

#[test]
fn build_error_auto_classifies_by_status() {
    assert!(matches!(
        build_error(StatusCode::ParamError, "bad param"),
        BaseError::Validation { .. }
    ));
    assert!(matches!(
        build_error(StatusCode::ModelCallFailed, "call failed"),
        BaseError::Execution { .. }
    ));
    assert!(matches!(
        build_error(StatusCode::Error, "generic error"),
        BaseError::Framework { .. }
    ));
}

#[test]
fn raise_error_returns_error_for_status() {
    let e = raise_error(StatusCode::AgentToolExecutionError, "boom");
    assert_eq!(e.status(), StatusCode::AgentToolExecutionError);
}

// ==========================================================================
// format_template (源码: ErrorTest.testFormatTemplateMissingKeySafe)
// ==========================================================================

#[test]
fn format_template_replaces_missing_keys_with_missing_placeholder() {
    let template = StatusCode::WorkflowExecutionError.errmsg();
    let rendered = format_template(template, &HashMap::new());
    assert!(
        rendered.contains("<missing:"),
        "expected <missing:...> placeholders, got: {}",
        rendered
    );
}

// ==========================================================================
// to_map / to_string (源码: ErrorTest.BaseErrorConstruction)
// ==========================================================================

#[test]
fn to_map_contains_required_fields() {
    let details = json!({"key": "value"});
    let mut params = HashMap::new();
    params.insert("error_msg".into(), Value::String("timeout hit".into()));
    let e = build_error_full(
        StatusCode::AgentToolExecutionError,
        "fail",
        params,
        Some(details.clone()),
    );

    let map = e.to_map();
    assert_eq!(map["code"], StatusCode::AgentToolExecutionError.code());
    assert_eq!(map["status"], StatusCode::AgentToolExecutionError.name());
    assert_eq!(map["message"], "fail");
    assert_eq!(map["raw_message"], StatusCode::AgentToolExecutionError.errmsg());
    assert_eq!(map["details"], details);
    assert!(map.get("params").is_some());
}

#[test]
fn to_string_includes_code_and_message() {
    let e = build_error(StatusCode::Error, "something wrong");
    let s = format!("{}", e);
    assert!(s.contains("something wrong"), "got: {}", s);
    assert!(s.contains("ERROR"), "got: {}", s);
}

// ==========================================================================
// recoverable / fatal 语义 (源码: ErrorTest.ExceptionHierarchy)
// ==========================================================================

#[test]
fn recovery_and_fatality_semantics() {
    // execution -> recoverable, not fatal
    let execution = build_error(StatusCode::ModelCallFailed, "runtime");
    assert!(execution.is_recoverable());
    assert!(!execution.is_fatal());

    // framework -> not recoverable, fatal
    let framework = build_error(StatusCode::Error, "infra");
    assert!(!framework.is_recoverable());
    assert!(framework.is_fatal());

    // validation -> not recoverable, not fatal
    let validation = build_error(StatusCode::ParamError, "input");
    assert!(!validation.is_recoverable());
    assert!(!validation.is_fatal());

    // termination -> not recoverable, not fatal
    let termination = terminate(StatusCode::Success, "done");
    assert!(!termination.is_recoverable());
    assert!(!termination.is_fatal());
}

#[test]
fn runner_termination_carries_reason() {
    let e = runner_terminate("max iterations", StatusCode::RunnerTerminationError);
    assert_eq!(e.message(), "max iterations");
    assert!(!e.is_recoverable());
    assert!(e.is_termination());
}

// ==========================================================================
// error factory 方法 (源码: ErrorTest.ErrorHelperTests)
// ==========================================================================

#[test]
fn error_factory_methods_classify_correctly() {
    assert!(matches!(
        system_error(StatusCode::Error, "x"),
        BaseError::Framework { .. }
    ));
    assert!(matches!(
        validate_error(StatusCode::SchemaValidateInvalid, "x"),
        BaseError::Validation { .. }
    ));
    assert!(matches!(
        terminate(StatusCode::Success, "x"),
        BaseError::Termination { .. }
    ));
}

// ==========================================================================
// StatusMapping 解析 (源码: ErrorTest.StatusMappingTests)
// ==========================================================================

#[test]
fn status_mapping_resolves_by_keyword_and_default() {
    // validation 关键字
    assert_eq!(
        resolve_exception_class(StatusCode::WorkflowExecuteInputInvalid),
        ExceptionClass::Validation
    );
    // execution 关键字
    assert_eq!(
        resolve_exception_class(StatusCode::WorkflowExecutionError),
        ExceptionClass::Execution
    );
    // init_failed -> execution（Rust 关键字规则）
    assert_eq!(
        resolve_exception_class(StatusCode::ComponentLlmInitFailed),
        ExceptionClass::Execution
    );
    // 默认 -> framework
    assert_eq!(
        resolve_exception_class(StatusCode::Error),
        ExceptionClass::Framework
    );
}

// ==========================================================================
// 集成测试（原 src/tests/migrate/it，已按模块并入本文件）
// ==========================================================================
// Java `systemtest/CommonModuleSystemTest.java`（ErrorTests 子类）：
// - testErrorHelperBuild（Rust 返回 BaseError，断言 message 非空，语义等价）
// - testErrorHelperRaise（Java 抛异常；Rust 不抛，改为断言 status 码）

#[test]
fn error_helper_builds_error_with_message() {
    // Java testErrorHelperBuild
    let err = build_error(StatusCode::Error, "boom");
    assert!(!err.message().is_empty());
}

#[test]
fn error_helper_raise_error_has_status_code() {
    // Java testErrorHelperRaise（Rust 不抛异常，返回 BaseError；断言语义等价）
    let err = build_error(StatusCode::Error, "raised");
    assert_eq!(err.status(), StatusCode::Error);
}