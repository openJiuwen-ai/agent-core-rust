//! Schema utilities - mirrors Java `com.openjiuwen.core.common.utils.SchemaUtils`.
//!
//! JSON Schema validation, default-value population, and null-value cleaning,
//! hand-written over `serde_json::Value` (no `jsonschema` crate dependency).
//!
//! Java `Map<String, Object>` -> `serde_json::Value` (object variant).
//! Java `ValidationError` -> `BaseError` (Validation class, via
//! `StatusCode::SchemaValidateInvalid` / `SchemaFormatInvalid`).
//!
//! Note: Java `getSchemaDict(Class)` uses Jackson reflection to build a schema
//! from a class. Rust uses `#[derive(Serialize, Deserialize)]` for direct
//! (de)serialization, so runtime schema introspection is unnecessary - the
//! equivalent capability already exists via serde. Not translated.

use crate::common::exception::{build_error_full, BaseError, StatusCode};
use serde_json::{Map, Value};
use std::collections::HashMap;

// ======================== Public API ========================

/// Format data according to a JSON Schema, filling defaults and validating.
/// Mirrors Java `formatWithSchema(data, schema)`.
pub fn format_with_schema(data: &Value, schema: &Value) -> Result<Value, BaseError> {
    format_with_schema_full(data, schema, false, false)
}

/// Format data with optional validation skip.
/// Mirrors Java `formatWithSchema(data, schema, skipValidate)`.
pub fn format_with_schema_skip_validate(
    data: &Value,
    schema: &Value,
    skip_validate: bool,
) -> Result<Value, BaseError> {
    format_with_schema_full(data, schema, false, skip_validate)
}

/// Format data with optional null removal and validation skip.
/// Mirrors Java `formatWithSchema(data, schema, skipNoneValue, skipValidate)`.
pub fn format_with_schema_full(
    data: &Value,
    schema: &Value,
    skip_none: bool,
    skip_validate: bool,
) -> Result<Value, BaseError> {
    if data.is_null() {
        return Err(schema_error(
            StatusCode::SchemaFormatInvalid,
            "data is null",
            data,
        ));
    }

    let new_data = if skip_none {
        remove_none_values(data)
    } else {
        data.clone()
    };
    let with_defaults = apply_defaults(&new_data, schema)?;
    if !skip_validate {
        validate_with_schema(&with_defaults, schema)?;
    }
    Ok(with_defaults)
}

/// Validate data against a JSON Schema (required fields, type checking, constraints).
/// Mirrors Java `validateWithSchema(data, schema)`.
pub fn validate_with_schema(data: &Value, schema: &Value) -> Result<(), BaseError> {
    if data.is_null() {
        return Err(schema_error(
            StatusCode::SchemaValidateInvalid,
            "data is null",
            data,
        ));
    }

    let inner = || -> Result<(), String> {
        let data_obj = data
            .as_object()
            .ok_or_else(|| "data is not an object".to_string())?;
        let properties = schema.get("properties").and_then(|v| v.as_object());
        let required: Vec<String> = schema
            .get("required")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let additional = schema.get("additionalProperties");

        // Default to false when additionalProperties is not specified and there
        // are property constraints (matches Python/Java behavior).
        let has_constraint = properties.map(|p| !p.is_empty()).unwrap_or(false);
        let allow_additional = !has_constraint || matches!(additional, Some(Value::Bool(true)));

        if !allow_additional {
            if let Some(props) = properties {
                for field in data_obj.keys() {
                    if !props.contains_key(field) {
                        return Err(format!("Unexpected keyword argument: {}", field));
                    }
                }
            }
        }

        for field in &required {
            if !data_obj.contains_key(field) {
                return Err(format!("Missing required field: {}", field));
            }
        }

        if let Some(props) = properties {
            for (field_name, field_schema) in props {
                if let Some(value) = data_obj.get(field_name) {
                    validate_field(field_name, value, field_schema)?;
                }
            }
        }
        Ok(())
    };

    inner().map_err(|reason| schema_error(StatusCode::SchemaValidateInvalid, &reason, data))
}

/// Apply default values from schema to data for missing fields.
/// Mirrors Java `applyDefaults(data, schema)`. Returns a new value; the input
/// is unchanged. Default-value type is validated against the field's `type`.
pub fn apply_defaults(data: &Value, schema: &Value) -> Result<Value, BaseError> {
    let mut result = data.clone();
    if let Some(props) = schema.get("properties").and_then(|v| v.as_object()) {
        if let Some(obj) = result.as_object_mut() {
            for (field_name, field_schema) in props {
                if !obj.contains_key(field_name) {
                    if let Some(default) = field_schema.get("default") {
                        if !default.is_null() {
                            if let Some(t) = field_schema.get("type").and_then(|v| v.as_str()) {
                                validate_default_value_type(field_name, default, t, data)?;
                            }
                        }
                        obj.insert(field_name.clone(), default.clone());
                    }
                }
            }
        }
    }
    Ok(result)
}

/// Recursively remove null values from a data structure.
/// Mirrors Java `removeNoneValues(data)`. Returns `Value::Null` when the
/// structure is empty after cleaning (Java returns null).
pub fn remove_none_values(data: &Value) -> Value {
    remove_none_value(data).unwrap_or(Value::Null)
}

// ======================== Internal helpers ========================

fn remove_none_value(value: &Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::Object(map) => {
            let mut cleaned = Map::new();
            for (k, v) in map {
                if let Some(cv) = remove_none_value(v) {
                    cleaned.insert(k.clone(), cv);
                }
            }
            if cleaned.is_empty() {
                None
            } else {
                Some(Value::Object(cleaned))
            }
        }
        Value::Array(arr) => {
            let mut cleaned = Vec::new();
            for item in arr {
                if let Some(cv) = remove_none_value(item) {
                    cleaned.push(cv);
                }
            }
            if cleaned.is_empty() {
                None
            } else {
                Some(Value::Array(cleaned))
            }
        }
        _ => Some(value.clone()),
    }
}

/// Validate a single field value against its schema constraints.
fn validate_field(field: &str, value: &Value, field_schema: &Value) -> Result<(), String> {
    let type_str = match field_schema.get("type").and_then(|v| v.as_str()) {
        Some(t) => t,
        None => return Ok(()),
    };

    match type_str {
        "string" => {
            let s = value
                .as_str()
                .ok_or_else(|| "Input should be a valid string".to_string())?;
            validate_string_constraints(field, s, field_schema)?;
        }
        "integer" => {
            let n = match value.as_number() {
                Some(n) => n.as_f64().unwrap_or(0.0),
                None => {
                    if value.is_string() {
                        return Err(
                            "Input should be a valid integer, unable to parse string as an integer"
                                .into(),
                        );
                    }
                    return Err("Input should be a valid integer".into());
                }
            };
            validate_numeric_constraints(field, n, field_schema)?;
        }
        "number" => {
            let n = match value.as_number() {
                Some(n) => n.as_f64().unwrap_or(0.0),
                None => {
                    if value.is_string() {
                        return Err(
                            "Input should be a valid number, unable to parse string as a number"
                                .into(),
                        );
                    }
                    return Err("Input should be a valid number".into());
                }
            };
            validate_numeric_constraints(field, n, field_schema)?;
        }
        "boolean" => {
            if !value.is_boolean() {
                return Err("Input should be a valid boolean".into());
            }
        }
        "array" => {
            let arr = value
                .as_array()
                .ok_or_else(|| "Input should be a valid array".to_string())?;
            validate_array_constraints(field, arr, field_schema)?;
        }
        "object" => {
            if !value.is_object() {
                return Err("Input should be a valid object".into());
            }
        }
        _ => { /* no-op for unknown types */ }
    }
    Ok(())
}

fn validate_string_constraints(
    field: &str,
    value: &str,
    field_schema: &Value,
) -> Result<(), String> {
    let len = value.chars().count() as i64;
    if let Some(min) = get_int_or_null(field_schema, "minLength") {
        if len < min {
            return Err(format!(
                "Field '{}' length {} is less than minLength {}",
                field, len, min
            ));
        }
    }
    if let Some(max) = get_int_or_null(field_schema, "maxLength") {
        if len > max {
            return Err(format!(
                "Field '{}' length {} exceeds maxLength {}",
                field, len, max
            ));
        }
    }
    Ok(())
}

fn validate_numeric_constraints(
    field: &str,
    value: f64,
    field_schema: &Value,
) -> Result<(), String> {
    if let Some(min) = field_schema.get("minimum").and_then(|v| v.as_f64()) {
        if value < min {
            return Err(format!(
                "Field '{}' value {} is less than minimum {}",
                field, value, min
            ));
        }
    }
    if let Some(max) = field_schema.get("maximum").and_then(|v| v.as_f64()) {
        if value > max {
            return Err(format!(
                "Field '{}' value {} exceeds maximum {}",
                field, value, max
            ));
        }
    }
    Ok(())
}

fn validate_array_constraints(
    field: &str,
    value: &[Value],
    field_schema: &Value,
) -> Result<(), String> {
    let len = value.len() as i64;
    if let Some(min) = get_int_or_null(field_schema, "minItems") {
        if len < min {
            return Err(format!(
                "Field '{}' size {} is less than minItems {}",
                field, len, min
            ));
        }
    }
    if let Some(max) = get_int_or_null(field_schema, "maxItems") {
        if len > max {
            return Err(format!(
                "Field '{}' size {} exceeds maxItems {}",
                field, len, max
            ));
        }
    }
    Ok(())
}

/// Validate that a default value matches the expected type (pydantic-style error).
fn validate_default_value_type(
    field: &str,
    value: &Value,
    expected: &str,
    data: &Value,
) -> Result<(), BaseError> {
    let type_match = match expected {
        "string" => value.is_string(),
        "integer" => value.is_number(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    };

    if !type_match {
        let pydantic_type = match expected {
            "string" => "string_type",
            "integer" => "int_type",
            "number" => "float_type",
            "boolean" => "bool_type",
            "array" => "list_type",
            "object" => "dict_type",
            other => {
                return Err(schema_error(
                    StatusCode::SchemaValidateInvalid,
                    &format!("unknown type: {}", other),
                    data,
                ))
            }
        };
        let reason = format!(
            "1 validation error for DynamicModel\n{}\n  Input should be a valid {} [type={}, input_value={}, input_type={}]",
            field,
            expected,
            pydantic_type,
            value,
            pydantic_input_type(value)
        );
        return Err(schema_error(
            StatusCode::SchemaValidateInvalid,
            &reason,
            data,
        ));
    }
    Ok(())
}

fn pydantic_input_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "int"
            } else {
                "float"
            }
        }
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Get an integer field from a schema (accepts int or float, like Java Number.intValue()).
fn get_int_or_null(schema: &Value, key: &str) -> Option<i64> {
    schema
        .get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

/// Build a Validation BaseError carrying `reason` + `data` params
/// (mirrors Java `new ValidationError(status, null, null, null, Map.of(...))`).
fn schema_error(status: StatusCode, reason: &str, data: &Value) -> BaseError {
    let mut params = HashMap::new();
    params.insert("reason".to_string(), Value::String(reason.to_string()));
    params.insert("data".to_string(), data.clone());
    build_error_full(status, reason, params, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn apply_defaults_fills_missing() {
        let data = json!({"name": "x"});
        let schema = json!({"properties": {"name": {"type":"string"}, "count": {"type":"integer","default": 5}}});
        let result = apply_defaults(&data, &schema).unwrap();
        assert_eq!(result["count"], 5);
        assert_eq!(result["name"], "x");
    }

    #[test]
    fn apply_defaults_keeps_present_values() {
        let data = json!({"count": 99});
        let schema = json!({"properties": {"count": {"type":"integer","default": 5}}});
        let result = apply_defaults(&data, &schema).unwrap();
        assert_eq!(result["count"], 99);
    }

    #[test]
    fn apply_defaults_rejects_wrong_default_type() {
        let data = json!({});
        let schema = json!({"properties": {"count": {"type":"integer","default": "not-a-number"}}});
        assert!(apply_defaults(&data, &schema).is_err());
    }

    #[test]
    fn validate_required_missing() {
        let data = json!({"name":"x"});
        let schema = json!({"required":["name","age"], "properties":{"name":{"type":"string"},"age":{"type":"integer"}}});
        assert!(validate_with_schema(&data, &schema).is_err());
    }

    #[test]
    fn validate_string_min_length() {
        let data = json!({"name":"ab"});
        let schema = json!({"properties":{"name":{"type":"string","minLength":5}}});
        assert!(validate_with_schema(&data, &schema).is_err());
    }

    #[test]
    fn validate_numeric_minimum() {
        let data = json!({"age":-1});
        let schema = json!({"properties":{"age":{"type":"integer","minimum":0}}});
        assert!(validate_with_schema(&data, &schema).is_err());
    }

    #[test]
    fn validate_array_max_items() {
        let data = json!({"items":[1,2,3]});
        let schema = json!({"properties":{"items":{"type":"array","maxItems":2}}});
        assert!(validate_with_schema(&data, &schema).is_err());
    }

    #[test]
    fn validate_ok() {
        let data = json!({"name":"hello","age":30});
        let schema = json!({"required":["name"],"properties":{"name":{"type":"string","minLength":3},"age":{"type":"integer","minimum":0}}});
        assert!(validate_with_schema(&data, &schema).is_ok());
    }

    #[test]
    fn validate_extra_field_rejected_by_default() {
        let data = json!({"name":"x","extra":1});
        let schema = json!({"properties":{"name":{"type":"string"}}});
        // additionalProperties defaults to false when properties present
        assert!(validate_with_schema(&data, &schema).is_err());
    }

    #[test]
    fn validate_additional_properties_true_allows_extra() {
        let data = json!({"name":"x","extra":1});
        let schema = json!({"properties":{"name":{"type":"string"}},"additionalProperties":true});
        assert!(validate_with_schema(&data, &schema).is_ok());
    }

    #[test]
    fn validate_wrong_type() {
        let data = json!({"name":123});
        let schema = json!({"properties":{"name":{"type":"string"}}});
        assert!(validate_with_schema(&data, &schema).is_err());
    }

    #[test]
    fn remove_none_values_strips_nulls() {
        let data = json!({"a":1,"b":null,"c":{"d":null,"e":2}});
        let cleaned = remove_none_values(&data);
        assert_eq!(cleaned, json!({"a":1,"c":{"e":2}}));
    }

    #[test]
    fn remove_none_values_all_null_returns_null() {
        let data = json!({"a":null});
        let cleaned = remove_none_values(&data);
        assert!(cleaned.is_null());
    }

    #[test]
    fn remove_none_values_in_arrays() {
        let data = json!({"items":[1,null,2,null]});
        let cleaned = remove_none_values(&data);
        assert_eq!(cleaned, json!({"items":[1,2]}));
    }

    #[test]
    fn format_with_schema_applies_defaults_and_validates() {
        let data = json!({"name":"hi"});
        let schema = json!({"required":["name"],"properties":{"name":{"type":"string","minLength":1},"count":{"type":"integer","default":10}}});
        let result = format_with_schema(&data, &schema).unwrap();
        assert_eq!(result["count"], 10);
        assert_eq!(result["name"], "hi");
    }

    #[test]
    fn format_with_schema_null_data_errors() {
        let schema = json!({"properties":{}});
        assert!(format_with_schema(&Value::Null, &schema).is_err());
    }

    #[test]
    fn format_with_schema_skip_none_then_apply() {
        let data = json!({"name":"hi","ghost":null});
        let schema =
            json!({"properties":{"name":{"type":"string"},"count":{"type":"integer","default":1}}});
        let result = format_with_schema_full(&data, &schema, true, false).unwrap();
        assert_eq!(result["count"], 1);
        assert!(result.get("ghost").is_none());
    }

    #[test]
    fn format_with_schema_skip_validate_keeps_bad_data() {
        let data = json!({"name":"ab"}); // too short
        let schema = json!({"properties":{"name":{"type":"string","minLength":5}}});
        // skip_validate -> no error, data returned as-is (defaults applied)
        let result = format_with_schema_skip_validate(&data, &schema, true).unwrap();
        assert_eq!(result["name"], "ab");
    }

    #[test]
    fn schema_error_is_validation_class() {
        let e = schema_error(StatusCode::SchemaValidateInvalid, "boom", &Value::Null);
        assert!(matches!(e, BaseError::Validation { .. }));
        assert_eq!(e.code(), StatusCode::SchemaValidateInvalid.code());
        assert_eq!(e.message(), "boom");
        assert_eq!(e.params().get("reason").unwrap(), "boom");
    }
}

/// 迁移自 `utils/SchemaUtilsTest.java`：Java `Map<String,Object>` 用 `serde_json::Value`
/// 表达，`ValidationError` 用 `BaseError`（Validation class）表达。反映射的
/// `getSchemaDict(Class)` 因 Rust 用 `serde` derive、无运行期类反射而不迁移。
///
/// 原位于 `src/tests/rust/tests/migrate/common/utils.rs`；2026-10-11（C01 门面收窄）
/// `common::utils` 转 `pub(crate)` 后按既定口径内迁至本模块。
#[cfg(test)]
mod migrate_tests {
    use super::*;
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
    fn format_with_schema_null_data_errors_java_parity() {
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
    fn validate_with_schema_null_data_errors_java_parity() {
        let schema = user_schema();
        assert!(validate_with_schema(&Value::Null, &schema).is_err());
    }
}
