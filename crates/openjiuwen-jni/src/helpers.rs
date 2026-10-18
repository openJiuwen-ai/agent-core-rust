use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

use openjiuwen_core::common::exception::BaseError;

/// Resolve a class for callers that may be running on an attached native thread.
///
/// `JNIEnv::find_class` resolves against the *boot* class loader when it is called from
/// a thread that entered the VM through `AttachCurrentThread` — on Android that loader
/// cannot see application classes, ART leaves a pending `ClassNotFoundException`, and
/// the next JNI call aborts the process with
/// `No pending exception expected: java.lang.ClassNotFoundException`. Desktop JVMs use
/// the application loader as the system loader, so the same code has always worked
/// there and this trap only appears on Android.
///
/// [`cache_class_loader`] records the application `ClassLoader` during `JNI_OnLoad`,
/// where `find_class` still runs on a Java frame. On Android this function prefers that
/// cached loader and falls back to the plain lookup; on every other target it *is* the
/// plain lookup, so behaviour outside Android is unchanged.
pub fn find_class<'local>(
    env: &mut JNIEnv<'local>,
    name: &str,
) -> jni::errors::Result<JClass<'local>> {
    #[cfg(target_os = "android")]
    {
        if let Some(class) = android::find_class_via_cached_loader(env, name) {
            return Ok(class);
        }
        // A pending ClassNotFoundException aborts the VM on the next JNI entry
        // ("No pending exception expected"), and every caller here treats a miss as a
        // soft failure, so report Err with a clean environment.
        let result = env.find_class(name);
        if result.is_err() {
            let _ = env.exception_clear();
        }
        return result;
    }
    #[cfg(not(target_os = "android"))]
    env.find_class(name)
}

/// Cache the application class loader (Android only; a no-op elsewhere).
///
/// Must be called from `JNI_OnLoad`: at that point the current thread still has a Java
/// frame, so `find_class` resolves through the loader that called `System.loadLibrary`.
pub fn cache_class_loader(env: &mut JNIEnv) {
    #[cfg(target_os = "android")]
    android::cache_class_loader(env);
    #[cfg(not(target_os = "android"))]
    {
        let _ = env;
    }
}

#[cfg(target_os = "android")]
mod android {
    use jni::objects::{GlobalRef, JClass, JObject, JValue};
    use jni::JNIEnv;
    use std::sync::OnceLock;

    /// Loader that resolved the JNI bridge classes; set once from `JNI_OnLoad`.
    static APP_CLASS_LOADER: OnceLock<GlobalRef> = OnceLock::new();

    pub fn cache_class_loader(env: &mut JNIEnv) {
        if APP_CLASS_LOADER.get().is_some() {
            return;
        }

        let Ok(bridge) = env.find_class("com/openjiuwen/jni/NativeLibLoader") else {
            let _ = env.exception_clear();
            return;
        };
        // `bridge` is the java.lang.Class instance itself, so getClassLoader() on it
        // yields the loader that resolved it (the app loader). Calling getClass() first
        // would return java.lang.Class and its loader — the boot loader.
        let bridge_obj = JObject::from(bridge);

        let Ok(loader_value) = env.call_method(
            &bridge_obj,
            "getClassLoader",
            "()Ljava/lang/ClassLoader;",
            &[],
        ) else {
            let _ = env.exception_clear();
            return;
        };
        let Ok(loader_obj) = loader_value.l() else {
            return;
        };
        if loader_obj.is_null() {
            return;
        }

        if let Ok(global) = env.new_global_ref(loader_obj) {
            let _ = APP_CLASS_LOADER.set(global);
        }
    }

    /// `ClassLoader.loadClass(name)` through the cached loader, or `None` when the
    /// loader is unavailable or the lookup fails (caller then falls back).
    pub fn find_class_via_cached_loader<'local>(
        env: &mut JNIEnv<'local>,
        name: &str,
    ) -> Option<JClass<'local>> {
        let loader = APP_CLASS_LOADER.get()?;
        let jname = env.new_string(name.replace('/', ".")).ok()?;
        let jname_obj = JObject::from(jname);
        // The global ref stays alive for the process lifetime, so borrowing its handle
        // for the duration of this call is sound.
        let loader_obj = unsafe { JObject::from_raw(loader.as_raw()) };

        let result = env.call_method(
            &loader_obj,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&jname_obj)],
        );

        match result {
            Ok(value) => value.l().ok().map(JClass::from),
            Err(_) => {
                // loadClass throws ClassNotFoundException; clear it so the fallback
                // lookup starts from a clean slate instead of aborting the VM.
                let _ = env.exception_clear();
                None
            }
        }
    }
}


pub fn extract_jstring(env: &mut JNIEnv, js: JString) -> String {
    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
}

pub fn extract_optional_jstring(env: &mut JNIEnv, js: JString) -> Option<String> {
    let s = extract_jstring(env, js);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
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
        Ok(jvalue) => match jvalue.l() {
            Ok(jobj) => {
                let js = JString::from(jobj);
                env.get_string(&js).map(|s| s.into()).unwrap_or_default()
            }
            Err(_) => String::new(),
        },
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
