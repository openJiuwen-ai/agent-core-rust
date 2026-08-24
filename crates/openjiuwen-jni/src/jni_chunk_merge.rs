//! JNI bridge for streaming assistant-message-chunk merging (step 3d-2).
//!
//! Exposes `com/openjiuwen/jni/JniChunkMerge.nativeMergeChunks(leftJson, rightJson)`
//! → deserialize two Java-format `AssistantMessageChunk` JSON blobs, merge them
//! in Rust, reserialize to JSON. `AssistantMessageChunk.merge` (Java) delegates
//! here so the actual fragment-merge logic — content/reasoning_content concat,
//! tool-call bucketing on a stable key with priority
//! `index > id > name > anonymous`, finish_reason / parser_content / usage
//! precedence — runs in Rust. No merge behavioral logic lives in Java.
//!
//! We use a Java-format mirror struct (not the Rust core `AssistantMessageChunk`,
//! whose schema is narrower — it lacks `role`/`name`/`metadata`/`finish_reason`/
//! `parser_content` and serializes `type_` instead of `type`) so the Java JSON
//! round-trips losslessly. The merge algorithm is the faithful port of the
//! agent-core-java streaming-merge semantics.

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniChunkMerge";

/// Java-format tool call (field name `type`, not `type_`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct JToolCall {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default = "default_type", rename = "type")]
    type_: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    arguments: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    index: Option<u32>,
}

fn default_type() -> String {
    "function".to_string()
}

/// Usage metadata — pass-through (we take the last non-null).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct JUsageMetadata {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    total_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_name: Option<String>,
}

/// Java-format assistant message chunk — mirrors the Java `AssistantMessageChunk`
/// (which extends `AssistantMessage` extends `BaseMessage`) field set so the
/// JSON round-trips losslessly.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct JAssistantMessageChunk {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metadata: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<JToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    usage_metadata: Option<JUsageMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finish_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parser_content: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning_content: Option<String>,
}

/// Stable bucket key for a tool-call fragment. Priority `index > id > name > anon`.
/// Returns (key, has_index) — `has_index` lets us preserve an explicit positional
/// slot for indexed fragments (OpenAI streams `index` on every delta) while
/// id/name-keyed fragments (DeepSeek / GLM styles) bucket separately.
fn tool_call_key(tc: &JToolCall) -> String {
    if let Some(idx) = tc.index {
        return format!("__idx:{}", idx);
    }
    if let Some(id) = &tc.id {
        if !id.is_empty() {
            return format!("__id:{}", id);
        }
    }
    if !tc.name.is_empty() {
        return format!("__name:{}", tc.name);
    }
    "__anon".to_string()
}

/// Merge `right` into `left`, producing a new chunk. Faithful port of the
/// agent-core-java streaming-merge semantics:
/// - content: concatenate (string) or merge-parts (object) — here we concat
///   string content and last-wins for non-string.
/// - reasoning_content: concatenate.
/// - tool_calls: bucket fragments by stable key (index > id > name > anon),
///   concatenate `arguments` deltas, take last non-empty `id`/`name`/`type`/`index`.
/// - finish_reason / parser_content / usage_metadata / metadata: take `right`
///   when `right` carries a value (last-wins).
fn merge(left: JAssistantMessageChunk, right: &JAssistantMessageChunk) -> JAssistantMessageChunk {
    let mut out = left;

    // content: concat if both string; otherwise last-wins (right overrides).
    match (&out.content, &right.content) {
        (Some(serde_json::Value::String(a)), Some(serde_json::Value::String(b))) => {
            out.content = Some(serde_json::Value::String(format!("{}{}", a, b)));
        }
        (None, Some(_)) => out.content = right.content.clone(),
        (_, Some(_)) => out.content = right.content.clone(),
        _ => {}
    }

    // reasoning_content: concat.
    match (&out.reasoning_content, &right.reasoning_content) {
        (Some(a), Some(b)) => out.reasoning_content = Some(format!("{}{}", a, b)),
        (None, Some(_)) => out.reasoning_content = right.reasoning_content.clone(),
        _ => {}
    }

    // tool_calls: bucket-merge.
    if let Some(right_tcs) = &right.tool_calls {
        let mut bucket: BTreeMap<String, JToolCall> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        // Seed from the left (existing accumulated tool calls).
        if let Some(left_tcs) = &out.tool_calls {
            for tc in left_tcs {
                let k = tool_call_key(tc);
                if !bucket.contains_key(&k) {
                    order.push(k.clone());
                }
                bucket
                    .entry(k)
                    .and_modify(|e| merge_tool_call(e, tc))
                    .or_insert_with(|| tc.clone());
            }
        }
        // Merge in the right fragments.
        for tc in right_tcs {
            let k = tool_call_key(tc);
            if !bucket.contains_key(&k) {
                order.push(k.clone());
            }
            bucket
                .entry(k)
                .and_modify(|e| merge_tool_call(e, tc))
                .or_insert_with(|| tc.clone());
        }
        let merged: Vec<JToolCall> = order
            .into_iter()
            .filter_map(|k| bucket.remove(&k))
            .collect();
        out.tool_calls = if merged.is_empty() {
            None
        } else {
            Some(merged)
        };
    }

    // Last-wins fields.
    if right.finish_reason.is_some() {
        out.finish_reason = right.finish_reason.clone();
    }
    if right.parser_content.is_some() {
        out.parser_content = right.parser_content.clone();
    }
    if right.usage_metadata.is_some() {
        out.usage_metadata = right.usage_metadata.clone();
    }
    if right.metadata.is_some() {
        out.metadata = right.metadata.clone();
    }
    if right.tool_call_id.is_some() {
        out.tool_call_id = right.tool_call_id.clone();
    }
    if right.name.is_some() {
        out.name = right.name.clone();
    }
    if right.role.is_some() {
        out.role = right.role.clone();
    }
    out
}

/// Merge a tool-call fragment `src` into an existing bucket entry `dst`:
/// concatenate `arguments` deltas, take last non-empty `id`/`name`/`type`/`index`.
fn merge_tool_call(dst: &mut JToolCall, src: &JToolCall) {
    if let Some(id) = &src.id {
        if !id.is_empty() {
            dst.id = Some(id.clone());
        }
    }
    if !src.type_.is_empty() {
        dst.type_ = src.type_.clone();
    }
    if !src.name.is_empty() {
        dst.name = src.name.clone();
    }
    if src.index.is_some() {
        dst.index = src.index;
    }
    // arguments: append the delta fragment (LLM streams partial JSON args).
    if !src.arguments.is_empty() {
        dst.arguments.push_str(&src.arguments);
    }
}

/// Register JniChunkMerge native methods — called from JNI_OnLoad.
pub fn register_chunk_merge_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeMergeChunks"),
        sig: jni::strings::JNIString::from(
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        ),
        fn_ptr: chunk_merge_native as *mut std::ffi::c_void,
    }];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniChunkMerge native methods: {}", e));
}

#[no_mangle]
pub extern "system" fn chunk_merge_native(
    mut env: JNIEnv,
    _class: JClass,
    left_json: JString,
    right_json: JString,
) -> jstring {
    let left_str = extract_jstring(&mut env, left_json);
    let right_str = extract_jstring(&mut env, right_json);

    let result: Result<String, String> = (|| {
        let left: JAssistantMessageChunk = if left_str.is_empty() {
            JAssistantMessageChunk::default()
        } else {
            serde_json::from_str(&left_str)
                .map_err(|e| format!("nativeMergeChunks: invalid left json: {}", e))?
        };
        let right: JAssistantMessageChunk = if right_str.is_empty() {
            JAssistantMessageChunk::default()
        } else {
            serde_json::from_str(&right_str)
                .map_err(|e| format!("nativeMergeChunks: invalid right json: {}", e))?
        };
        let merged = merge(left, &right);
        serde_json::to_string(&merged)
            .map_err(|e| format!("nativeMergeChunks: serialize failed: {}", e))
    })();

    match result {
        Ok(json) => new_jstring(&mut env, &json),
        Err(msg) => jni_error_json(&mut env, &msg, 120200),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_concatenates_content() {
        let left = JAssistantMessageChunk {
            content: Some(serde_json::Value::String("hel".to_string())),
            ..Default::default()
        };
        let right = JAssistantMessageChunk {
            content: Some(serde_json::Value::String("lo".to_string())),
            ..Default::default()
        };
        let merged = merge(left, &right);
        assert_eq!(
            merged.content,
            Some(serde_json::Value::String("hello".to_string()))
        );
    }

    #[test]
    fn merge_buckets_tool_calls_by_index() {
        // Two deltas with index 0 — arguments should concatenate.
        let left = JAssistantMessageChunk {
            tool_calls: Some(vec![JToolCall {
                index: Some(0),
                id: Some("call_1".to_string()),
                name: "search".to_string(),
                arguments: "{\"q\":".to_string(),
                type_: "function".to_string(),
            }]),
            ..Default::default()
        };
        let right = JAssistantMessageChunk {
            tool_calls: Some(vec![JToolCall {
                index: Some(0),
                arguments: " \"hi\"}".to_string(),
                ..Default::default()
            }]),
            ..Default::default()
        };
        let merged = merge(left, &right);
        let tcs = merged.tool_calls.expect("tool_calls");
        assert_eq!(tcs.len(), 1);
        assert_eq!(tcs[0].name, "search");
        assert_eq!(tcs[0].id, Some("call_1".to_string()));
        assert_eq!(tcs[0].arguments, "{\"q\": \"hi\"}");
    }

    #[test]
    fn merge_finish_reason_last_wins() {
        let left = JAssistantMessageChunk {
            finish_reason: Some("null".to_string()),
            ..Default::default()
        };
        let right = JAssistantMessageChunk {
            finish_reason: Some("stop".to_string()),
            ..Default::default()
        };
        let merged = merge(left, &right);
        assert_eq!(merged.finish_reason, Some("stop".to_string()));
    }

    #[test]
    fn merge_id_keyed_when_no_index() {
        // DeepSeek-style: id present, no index → bucket by id.
        let left = JAssistantMessageChunk {
            tool_calls: Some(vec![JToolCall {
                id: Some("abc".to_string()),
                name: "get_weather".to_string(),
                arguments: "{\"city\":".to_string(),
                type_: "function".to_string(),
                index: None,
            }]),
            ..Default::default()
        };
        let right = JAssistantMessageChunk {
            tool_calls: Some(vec![JToolCall {
                id: Some("abc".to_string()),
                arguments: " \"SF\"}".to_string(),
                index: None,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let merged = merge(left, &right);
        let tcs = merged.tool_calls.expect("tool_calls");
        assert_eq!(tcs.len(), 1);
        assert_eq!(tcs[0].name, "get_weather");
        assert_eq!(tcs[0].arguments, "{\"city\": \"SF\"}");
    }
}
