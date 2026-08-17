//! 迁移自 `utils/SchemaUtilsTest.java`。
//!
//! Rust 侧对应 `openjiuwen_core::common::utils`（`format_with_schema` / `validate_with_schema`）。
//! Java `Map<String,Object>` 用 `serde_json::Value` 表达；`ValidationError` 用
//! `BaseError`（Validation class）表达。反映射的 `getSchemaDict(Class)` 因 Rust 用
//! `serde` derive 而无运行期类反射，见 `mod.rs`。

use openjiuwen_core::common::utils::{format_with_schema, validate_with_schema};
use serde_json::{json, Value};

/// 与 Java `createUserSchema()` 对应的 JSON Schema（USER_SCHEMA 镜像）。
fn user_schema() -> Value {
    json!({
        "type": "object",
        "title": "User",
        "properties": {
            "name": {"type": "string", "default": "Anonymous", "minLength": 1, "maxLength": 50},
            "age": {"type": "integer", "default": 18, "minimum": 0, "maximum": 150},
            "email": {"type": "string", "default": "user@example.com"},
            "is_active": {"type": "boolean", "default": true},
            "tags": {"type": "array", "items": {"type": "string"}, "default": ["new_user"], "minItems": 1},
            "metadata": {"type": "object", "default": {}, "additionalProperties": true}
        },
        "required": ["name", "age", "email"]
    })
}

/// 去掉 `required` 的宽松 schema（对应 Java `testFormatEmptyDict` / `testDefaultListAndMap`）。
fn relaxed_user_schema() -> Value {
    let mut schema = user_schema();
    if let Value::Object(map) = &mut schema {
        map.remove("required");
    }
    schema
}

// ==========================================================================
// formatWithSchema (源码: SchemaUtilsTest.testFormatWithJsonSchema atc.)
// ==========================================================================

#[test]
fn format_with_schema_fills_in_defaults() {
    let schema = user_schema();
    let data = json!({"name": "Jane Doe", "age": 25, "email": "jane@example.com"});
    let result = format_with_schema(&data, &schema).unwrap();

    assert_eq!(result["name"], "Jane Doe");
    assert_eq!(result["age"], 25);
    assert_eq!(result["email"], "jane@example.com");
    assert_eq!(result["is_active"], true); // 默认值
    assert_eq!(result["tags"], json!(["new_user"])); // 默认值
}

#[test]
fn format_with_schema_null_data_errors() {
    let schema = user_schema();
    assert!(format_with_schema(&Value::Null, &schema).is_err());
}

#[test]
fn format_with_schema_empty_map_populates_all_defaults() {
    let schema = relaxed_user_schema();
    let result = format_with_schema(&json!({}), &schema).unwrap();
    assert!(result.get("name").is_some());
    assert!(result.get("age").is_some());
    assert!(result.get("email").is_some());
}

#[test]
fn defaults_include_list_and_map_types() {
    let schema = relaxed_user_schema();
    let result = format_with_schema(&json!({}), &schema).unwrap();
    assert_eq!(result["tags"], json!(["new_user"]));
    assert!(result["metadata"].is_object());
}

#[test]
fn existing_values_are_not_overwritten_by_defaults() {
    let schema = user_schema();
    let data = json!({
        "name": "Custom Name",
        "age": 42,
        "email": "custom@example.com",
        "is_active": false,
        "tags": ["admin"]
    });
    let result = format_with_schema(&data, &schema).unwrap();
    assert_eq!(result["name"], "Custom Name");
    assert_eq!(result["age"], 42);
    assert_eq!(result["is_active"], false);
    assert_eq!(result["tags"], json!(["admin"]));
}

// ==========================================================================
// validateWithSchema (源码: SchemaUtilsTest.validation)
// ==========================================================================

#[test]
fn validate_with_schema_valid_data_passes() {
    let schema = user_schema();
    let data = json!({
        "name": "John Doe",
        "age": 30,
        "email": "john@example.com",
        "is_active": true,
        "tags": ["developer", "premium"],
        "metadata": {"created_at": "2024-01-01"}
    });
    assert!(validate_with_schema(&data, &schema).is_ok());
}

#[test]
fn validate_empty_string_violates_min_length() {
    let schema = user_schema();
    let data = json!({"name": "", "age": 30, "email": "test@example.com"});
    assert!(validate_with_schema(&data, &schema).is_err());
}

#[test]
fn validate_number_exceeding_maximum_fails() {
    let schema = user_schema();
    let data = json!({"name": "Test", "age": 200, "email": "test@example.com"});
    assert!(validate_with_schema(&data, &schema).is_err());
}

#[test]
fn validate_missing_required_field_fails() {
    let schema = user_schema();
    let data = json!({"name": "Test"});
    assert!(validate_with_schema(&data, &schema).is_err());
}

#[test]
fn validate_with_schema_null_data_errors() {
    let schema = user_schema();
    assert!(validate_with_schema(&Value::Null, &schema).is_err());
}