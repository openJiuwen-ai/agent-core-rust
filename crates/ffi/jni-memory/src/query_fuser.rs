//! K-V 召回融合改写的 JNI 门面——`com.openjiuwen.memory.KvQueryFuser`。
//!
//! 纯函数导出：query + 变量召回（searchMemory 返回的 `variables` 段
//! JSON）+ 词典 JSON → 融合改写后的 query。无状态、不触引擎句柄表，
//! 计算全部在 Rust fastpath（与写入快链路同一份词典 schema/规则）。
//!
//! 容错语义对齐 demo 侧「融合旁路失败不阻断对话」：参数非法或词典
//! 解析失败时**原样返回 query** 并记录日志（快链路永不放大故障），
//! 不抛 Java 异常。

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term_memory_lite::{fuse, KvDictionary};

const CLASS_PATH: &str = "com/openjiuwen/memory/KvQueryFuser";

/// 注册 `KvQueryFuser.fuse` 原生方法，兼容缺少该类的旧版 Java SDK。
pub(crate) fn register_query_fuser_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: "fuse".into(),
        sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
        fn_ptr: native_fuse as *mut std::ffi::c_void,
    }];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        let _ = env.exception_clear();
        log::warn!("KvQueryFuser JNI methods unavailable: {error}");
    }
}

/// `KvQueryFuser.fuse` 的 native 实现。错误一律降级为原 query 返回。
pub(crate) extern "system" fn native_fuse(
    mut env: JNIEnv,
    _class: JClass,
    query: JString,
    variables_json: JString,
    dictionary_json: JString,
) -> jstring {
    let query_text = read_string(&mut env, &query).unwrap_or_default();
    let result = fuse_with_arguments(&mut env, &query_text, &variables_json, &dictionary_json)
        .unwrap_or_else(|error| {
            log::warn!("KvQueryFuser.fuse failed, returning the original query: {error}");
            query_text.clone()
        });
    let output = env
        .new_string(result)
        .expect("fuse result string construction cannot fail for UTF-8 text");
    output.into_raw()
}

fn fuse_with_arguments(
    env: &mut JNIEnv,
    query: &str,
    variables_json: &JString,
    dictionary_json: &JString,
) -> Result<String, BaseError> {
    let variables_raw = read_string(env, variables_json)?;
    let dictionary_raw = read_string(env, dictionary_json)?;
    let dictionary = KvDictionary::parse(&dictionary_raw)?;
    let variables = parse_variables(&variables_raw)?;
    Ok(fuse(query, &variables, &dictionary))
}

fn read_string(env: &mut JNIEnv, value: &JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(crate::agent_memory::config_error(
            "KvQueryFuser arguments must not be null",
        ));
    }
    env.get_string(value)
        .map(Into::into)
        .map_err(|_| crate::agent_memory::config_error("Invalid KvQueryFuser string argument"))
}

/// 变量召回 JSON（对象形态，值可为字符串或数值）→ `(key, value)` 序列。
fn parse_variables(raw: &str) -> Result<Vec<(String, String)>, BaseError> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| crate::agent_memory::config_error("Invalid recalled variables JSON"))?;
    let object = value
        .as_object()
        .ok_or_else(|| crate::agent_memory::config_error("Recalled variables must be an object"))?;
    // preserve_order 的 serde_json::Map 保持插入序（对齐 searchMemory 返回序）
    Ok(object
        .iter()
        .map(|(key, value)| {
            let text = match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            (key.clone(), text)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_string_and_numeric_variable_values() {
        let variables = parse_variables(r#"{"氛围灯颜色":"红","氛围灯亮度":30}"#).expect("parse");
        assert_eq!(
            variables,
            vec![
                ("氛围灯颜色".to_string(), "红".to_string()),
                ("氛围灯亮度".to_string(), "30".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_non_object_variables() {
        assert!(parse_variables("[]").is_err());
        assert!(parse_variables("not json").is_err());
    }
}
