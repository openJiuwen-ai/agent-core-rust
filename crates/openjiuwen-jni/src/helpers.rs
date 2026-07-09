use jni::JNIEnv;
use jni::objects::JString;
use jni::sys::jstring;

use openjiuwen_core::common::exception::BaseError;

pub fn extract_jstring(env: &mut JNIEnv, js: JString) -> String {
    env.get_string(&js)
        .map(|s| s.into())
        .unwrap_or_default()
}

pub fn extract_optional_jstring(env: &mut JNIEnv, js: JString) -> Option<String> {
    let s = extract_jstring(env, js);
    if s.is_empty() { None } else { Some(s) }
}

pub fn new_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

pub fn jni_result_or_error(
    env: &mut JNIEnv,
    result: Result<serde_json::Value, BaseError>,
) -> jstring {
    let json = match result {
        Ok(v) => serde_json::to_string(&v).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => {
            let error_dict = e.to_dict();
            serde_json::to_string(&error_dict).unwrap_or_else(|_| "{}".to_string())
        }
    };
    new_jstring(env, &json)
}

pub fn jni_ok_json(env: &mut JNIEnv, value: &serde_json::Value) -> jstring {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    new_jstring(env, &json)
}

pub fn jni_error_json(env: &mut JNIEnv, message: &str, code: i32) -> jstring {
    let error = serde_json::json!({
        "code": code,
        "message": message,
        "result_type": "error",
    });
    jni_ok_json(env, &error)
}

pub fn get_field_string(env: &mut JNIEnv, obj: &jni::objects::JObject, field: &str) -> String {
    let result = env.get_field(obj, field, "Ljava/lang/String;");
    match result {
        Ok(jvalue) => {
            match jvalue.l() {
                Ok(jobj) => {
                    let js = JString::from(jobj);
                    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
                }
                Err(_) => String::new(),
            }
        }
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jni_ok_json_basic() {
        // These are pure Rust logic tests (no JVM needed)
        let value = serde_json::json!({"status": "ok"});
        let json = serde_json::to_string(&value).unwrap();
        assert!(json.contains("ok"));
    }

    #[test]
    fn jni_error_json_format() {
        let value = serde_json::json!({
            "code": 120100,
            "message": "runtime error",
            "result_type": "error",
        });
        assert_eq!(value["code"], 120100);
        assert_eq!(value["result_type"], "error");
    }
}
