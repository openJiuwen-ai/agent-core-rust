//! JSON 调用边界共用的配置错误与响应脱敏工具。
//!
//! 0.2.0（lite 引擎切换）后本模块不再承担引擎构建——创建的唯一入口是
//! `host_storage::create_with_storage`（宿主存储 adapter 必选）；原完整版
//! 引擎的模型/后端配置解析与聚合搜索随 memory-longterm 面一同出图。

use jni::{sys::jstring, JNIEnv};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use serde_json::{json, Value};

pub(crate) fn config_error(message: impl AsRef<str>) -> BaseError {
    build_error(StatusCode::ConfigError, message.as_ref())
}

pub(crate) fn response(
    env: &mut JNIEnv,
    result: Result<Value, BaseError>,
    secrets: &[String],
) -> jstring {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return crate::helpers::jni_error_json(env, "Agent JNI argument conversion failed", 120100);
    }
    let value = result.unwrap_or_else(|error| {
        json!({"code":error.code(), "status":error.status().name(),
            "message":redact(error.message(), secrets), "result_type":"error"})
    });
    crate::helpers::new_jstring(env, &value.to_string())
}

pub(crate) fn redact(message: &str, secrets: &[String]) -> String {
    let mut result = message.to_owned();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        result = result.replace(secret, "[REDACTED]");
    }
    result
}

pub(crate) fn collect_secrets(value: &Value, secrets: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if ["api_key", "apiKey", "authorization", "Authorization"].contains(&key.as_str()) {
                    if let Some(secret) = value.as_str().filter(|secret| !secret.is_empty()) {
                        if !secrets.iter().any(|known| known == secret) {
                            secrets.push(secret.to_owned());
                        }
                    }
                } else {
                    collect_secrets(value, secrets);
                }
            }
        }
        Value::Array(values) => values
            .iter()
            .for_each(|value| collect_secrets(value, secrets)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_secrets_walks_nested_objects_and_deduplicates() {
        let mut secrets = Vec::new();
        let value = json!({
            "api_key": "secret-a",
            "nested": {"authorization": "secret-b", "note": "x"},
            "list": [{"apiKey": "secret-a"}],
            "empty": "",
        });
        collect_secrets(&value, &mut secrets);
        assert_eq!(secrets, ["secret-a".to_string(), "secret-b".to_string()]);
    }

    #[test]
    fn redact_replaces_every_occurrence() {
        let masked = redact("a x1 b x1 c", &["x1".to_string()]);
        assert_eq!(masked, "a [REDACTED] b [REDACTED] c");
        // 空串不参与脱敏（避免把所有分隔符吃掉）
        assert_eq!(redact("plain", &["".to_string()]), "plain");
    }
}
