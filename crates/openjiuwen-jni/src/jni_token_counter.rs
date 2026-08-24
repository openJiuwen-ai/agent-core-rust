//! JNI bridge for the simple heuristic token counter (`SimpleTokenCounter`).
//!
//! The tokenisation heuristic (CJK chars * 8 + others, /4) and the
//! message/tool framing all live here in Rust. The Java `SimpleTokenCounter`
//! is a thin delegator that serialises messages/tools to JSON and calls these
//! native methods. No behavioural logic lives in Java (core rule: Rust
//! implements behaviour, Java is a thin delegation glue layer).
//!
//! Mirrors the vendored `openjiuwen_src` `SimpleTokenCounter` heuristic
//! verbatim: `<|start|>{role}\n{content}<|end|>` per message, plus tool-call
//! JSON for assistant messages, plus a per-list reply overhead of 3.

use jni::objects::{JClass, JString};
use jni::sys::jint;
use jni::JNIEnv;

use openjiuwen_core::foundation::llm::message::BaseMessage;
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniTokenCounter";

/// Approximate chars per token - tuned towards cl100k_base behaviour.
const CHARS_PER_TOKEN: i32 = 4;

/// Extra overhead at the end of a message/tool list.
const REPLY_OVERHEAD: i32 = 3;

/// CJK Unified Ideographs block (U+4E00..U+9FFF) -
/// matches Java's `Character.UnicodeBlock.CJK_UNIFIED_IDEOGRAPHS`.
fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
}

/// Core heuristic: CJK chars weigh 8, others weigh 1, divided by 4, min 1.
fn count_text(text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let mut chinese = 0i32;
    let mut other = 0i32;
    for c in text.chars() {
        if is_cjk(c) {
            chinese += 1;
        } else {
            other += 1;
        }
    }
    let weighted = chinese * 8 + other;
    std::cmp::max(1, weighted / CHARS_PER_TOKEN)
}

/// Deserialize a nullable JSON list arg. `"null"`/empty -> empty vec.
fn parse_json_vec<T: serde::de::DeserializeOwned>(s: &str) -> Vec<T> {
    if s.is_empty() || s == "null" {
        return Vec::new();
    }
    serde_json::from_str(s).unwrap_or_default()
}

/// `nativeCount(String text) -> int`
#[no_mangle]
pub extern "system" fn tc_native_count(mut env: JNIEnv, _class: JClass, text: JString) -> jint {
    let text = extract_jstring(&mut env, text);
    count_text(&text)
}

/// `nativeCountMessages(String messagesJson) -> int`
#[no_mangle]
pub extern "system" fn tc_native_count_messages(
    mut env: JNIEnv,
    _class: JClass,
    messages_json: JString,
) -> jint {
    let json = extract_jstring(&mut env, messages_json);
    let messages: Vec<BaseMessage> = parse_json_vec(&json);
    if messages.is_empty() {
        return 0;
    }
    let mut total = 0i32;
    for m in &messages {
        let piece = format!("<|start|>{}\n{}<|end|>", m.role, m.content_str());
        total += count_text(&piece);
        // Assistant messages carry tool-call payloads that add tokens.
        if m.role == "assistant" {
            if let Some(tc) = &m.tool_calls {
                if !tc.is_empty() {
                    let tc_json = serde_json::to_string(tc).unwrap_or_default();
                    total += count_text(&tc_json);
                }
            }
        }
    }
    total + REPLY_OVERHEAD
}

/// `nativeCountTools(String toolsJson) -> int`
#[no_mangle]
pub extern "system" fn tc_native_count_tools(
    mut env: JNIEnv,
    _class: JClass,
    tools_json: JString,
) -> jint {
    let json = extract_jstring(&mut env, tools_json);
    let tools: Vec<ToolInfo> = parse_json_vec(&json);
    if tools.is_empty() {
        return 0;
    }
    let mut total = 0i32;
    for (idx, t) in tools.iter().enumerate() {
        let function_obj = serde_json::json!({
            "name": t.name,
            "description": t.description,
            "parameters": t.parameters,
        });
        let json_str = serde_json::to_string(&function_obj).unwrap_or_default();
        let piece = format!("<|start|>functions.{}:{}\n{}<|end|>", t.name, idx, json_str);
        total += count_text(&piece);
    }
    total + REPLY_OVERHEAD
}

/// Register JniTokenCounter native methods - called from JNI_OnLoad.
pub fn register_token_counter_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCount"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)I"),
            fn_ptr: tc_native_count as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCountMessages"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)I"),
            fn_ptr: tc_native_count_messages as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCountTools"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)I"),
            fn_ptr: tc_native_count_tools as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!("Failed to register JniTokenCounter native methods: {}", e)
        });
}
