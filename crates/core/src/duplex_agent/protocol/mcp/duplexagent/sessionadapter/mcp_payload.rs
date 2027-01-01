use crate::common::utils::apply_defaults;
use serde_json::Value;

/// 在工具最终参数上填充缺省值并校验当前目录的 JSON Schema。
pub struct McpPayload;
impl McpPayload {
    /// 调用级 Schema 按工具名存放的元数据键。
    pub const INPUT_SCHEMA_META_KEY: &'static str = "_input_schema";

    /// 只读取当前工具名下的非空 Schema，不修改目录或调用元数据。
    pub fn request_schema<'a>(metadata: &'a Value, tool: &str) -> Option<&'a Value> {
        let schema = metadata.get(Self::INPUT_SCHEMA_META_KEY)?.get(tool)?;
        schema.as_object().filter(|m| !m.is_empty()).map(|_| schema)
    }

    /// 只按本次选中的 Schema 补缺省值并校验。调用级校验失败时不再尝试注册卡。
    pub fn prepare_for_tool(
        tool: &str,
        metadata: &Value,
        registered: &Value,
        json: &str,
    ) -> Option<String> {
        Self::prepare(
            Self::request_schema(metadata, tool).unwrap_or(registered),
            json,
        )
    }

    /// 返回校验后的参数。缺失字段才填默认值，显式 null 保持原样。
    /// 空模式直接返回原文，格式或约束不满足时返回空值。
    pub fn prepare(schema: &Value, json: &str) -> Option<String> {
        if schema.as_object()?.is_empty() {
            return Some(json.into());
        }
        let inputs = serde_json::from_str::<Value>(json).ok()?;
        if !inputs.is_object() {
            return None;
        }
        let args = apply_defaults(&inputs, schema).ok()?;
        valid(&args, schema, schema, 0).then(|| args.to_string())
    }
}

fn matches_type(value: &Value, name: &str) -> bool {
    match name {
        "string" => value.is_string(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|x| x.fract() == 0.0)
        }
        "number" => value.is_number(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    }
}

fn valid(value: &Value, schema: &Value, root: &Value, depth: u32) -> bool {
    if depth > 64 {
        return false;
    }
    if let Some(flag) = schema.as_bool() {
        return flag;
    }
    if !schema.is_object() {
        return false;
    }
    let check = |s: &Value| valid(value, s, root, depth + 1);
    if let Some(reference) = schema["$ref"].as_str() {
        if !reference
            .strip_prefix('#')
            .and_then(|p| root.pointer(p))
            .is_some_and(check)
        {
            return false;
        }
    }
    if let Some(kind) = schema.get("type") {
        let ok = match kind {
            Value::String(s) => matches_type(value, s),
            Value::Array(a) => a
                .iter()
                .filter_map(Value::as_str)
                .any(|k| matches_type(value, k)),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    if schema.get("const").is_some_and(|v| v != value)
        || schema["enum"]
            .as_array()
            .is_some_and(|a| !a.contains(value))
        || schema["allOf"]
            .as_array()
            .is_some_and(|a| !a.iter().all(check))
        || schema["anyOf"]
            .as_array()
            .is_some_and(|a| !a.iter().any(check))
        || schema["oneOf"]
            .as_array()
            .is_some_and(|a| a.iter().filter(|s| check(s)).count() != 1)
        || schema.get("not").is_some_and(check)
    {
        return false;
    }
    if let Some(guard) = schema.get("if") {
        let branch = if check(guard) { "then" } else { "else" };
        if schema.get(branch).is_some_and(|s| !check(s)) {
            return false;
        }
    }
    match value {
        Value::Object(object) => {
            if schema["required"].as_array().is_some_and(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .any(|k| !object.contains_key(k))
            }) {
                return false;
            }
            object.iter().all(|(key, item)| {
                schema["properties"]
                    .get(key)
                    .or_else(|| schema.get("additionalProperties"))
                    .is_none_or(|rule| valid(item, rule, root, depth + 1))
            })
        }
        Value::Array(a) => {
            let len = a.len() as u64;
            !schema["minItems"].as_u64().is_some_and(|min| len < min)
                && !schema["maxItems"].as_u64().is_some_and(|max| len > max)
                && schema
                    .get("items")
                    .is_none_or(|rule| a.iter().all(|item| valid(item, rule, root, depth + 1)))
        }
        Value::String(s) => {
            let len = s.chars().count() as u64;
            !schema["minLength"].as_u64().is_some_and(|min| len < min)
                && !schema["maxLength"].as_u64().is_some_and(|max| len > max)
                && schema["pattern"]
                    .as_str()
                    .is_none_or(|p| regex::Regex::new(p).is_ok_and(|re| re.is_match(s)))
        }
        Value::Number(n) => {
            let number = n.as_f64().unwrap_or_default();
            !schema["minimum"].as_f64().is_some_and(|min| number < min)
                && !schema["maximum"].as_f64().is_some_and(|max| number > max)
                && !schema["exclusiveMinimum"]
                    .as_f64()
                    .is_some_and(|min| number <= min)
                && !schema["exclusiveMaximum"]
                    .as_f64()
                    .is_some_and(|max| number >= max)
        }
        _ => true,
    }
}
