//! Photo attachments on merged A2A invoke results (方案一 extension; no Java
//! gold).
//!
//! The remote (B-side) executor lifts camera tool results into a structured
//! A2A artifact (`artifact_id = "photo"`, `Part::data { photo_url }`). This
//! module scans the raw (pre-merge) client event maps for those artifacts and
//! surfaces the URLs on the invoke result so the caller-side planner can
//! reference the photo without the remote LLM retyping the URL.
//!
//! The URLs are APPENDED to `output` (not only added as a top-level key)
//! because `unwrap_tool_result` only unwraps `output`/`response` — a
//! top-level `photo_urls` key alone would be dropped from the ToolMessage
//! content. The appended hint is the data-moment instruction for the
//! planner: it describes the display form (image cards below the reply) so
//! the narrative matches what the user actually sees, and forbids retyping
//! or analyzing the URL. The SA northbound (convert.rs) renders the photo in
//! the tool-result card and strips any URL/placeholder leakage from the
//! terminal text.

use serde_json::Value;

use super::RemoteInvokeResult;

/// Hint wrapped around the appended photo list. It must describe the REAL
/// display form so the planner's narrative matches what the user sees: the
/// photos render as image cards attached below the reply (UI ToolResultCard),
/// so the model refers to them naturally instead of phrasing for inline
/// content ("see below:").
const PHOTO_HINT_SUFFIX: &str = " — the photos are shown to the user as image cards below your reply; refer to them naturally; never retype, read, or analyze the URL]";

/// Scan raw client event maps for photo artifacts (`artifact_id = "photo"`,
/// data part carrying `photo_url`) and attach the collected URLs to the
/// invoke result. No-op when the remote side produced no photo artifacts.
pub(crate) fn apply_photo_attachments(
    result: &mut RemoteInvokeResult,
    raw_events: &[Value],
) {
    let urls = collect_photo_urls(raw_events);
    if urls.is_empty() {
        return;
    }
    result.insert(
        "photo_urls".to_string(),
        Value::Array(urls.iter().map(|u| Value::String(u.clone())).collect()),
    );
    let hint = format!("[attached photos: {}{PHOTO_HINT_SUFFIX}", urls.join(", "));
    match result.get_mut("output") {
        Some(Value::String(output)) if !output.trim().is_empty() => {
            // Idempotent: never append the hint twice on the same result.
            if !output.contains("[attached photos") {
                output.push('\n');
                output.push_str(&hint);
            }
        }
        _ => {
            result.insert("output".to_string(), Value::String(hint));
        }
    }
}

/// Collect relative photo URLs from photo artifacts, deduped in event order.
fn collect_photo_urls(raw_events: &[Value]) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for event in raw_events {
        let Some(artifact) = event
            .get("artifact_update")
            .and_then(|au| au.get("artifact"))
        else {
            continue;
        };
        let artifact_id = artifact
            .get("artifactId")
            .or_else(|| artifact.get("artifact_id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if artifact_id != "photo" {
            continue;
        }
        let Some(parts) = artifact.get("parts").and_then(Value::as_array) else {
            continue;
        };
        for part in parts {
            let Some(url) = part
                .get("data")
                .and_then(|d| d.get("photo_url"))
                .and_then(Value::as_str)
                .filter(|u| !u.trim().is_empty())
            else {
                continue;
            };
            if !urls.iter().any(|u| u == url) {
                urls.push(url.to_string());
            }
        }
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn photo_event(url: &str) -> Value {
        serde_json::json!({
            "artifact_update": {
                "task_id": "t1",
                "artifact": {
                    "artifactId": "photo",
                    "parts": [ { "data": { "photo_url": url } } ]
                }
            }
        })
    }

    fn text_artifact_event() -> Value {
        serde_json::json!({
            "artifact_update": {
                "task_id": "t1",
                "artifact": {
                    "artifactId": "agent-response",
                    "parts": [ { "text": "拍好了" } ]
                }
            }
        })
    }

    #[test]
    fn photo_artifacts_are_collected_and_hinted() {
        let mut result: RemoteInvokeResult = HashMap::new();
        result.insert("output".to_string(), Value::String("done".into()));
        apply_photo_attachments(
            &mut result,
            &[text_artifact_event(), photo_event("/photos/a.jpg")],
        );
        assert_eq!(
            result.get("photo_urls").unwrap(),
            &serde_json::json!(["/photos/a.jpg"])
        );
        let output = result.get("output").unwrap().as_str().unwrap();
        assert!(output.starts_with("done\n[attached photos: /photos/a.jpg"));
        assert!(output.contains("image cards below your reply"));
    }

    #[test]
    fn no_photo_artifacts_leaves_result_untouched() {
        let mut result: RemoteInvokeResult = HashMap::new();
        result.insert("output".to_string(), Value::String("done".into()));
        apply_photo_attachments(&mut result, &[text_artifact_event()]);
        assert!(result.get("photo_urls").is_none());
        assert_eq!(result.get("output").unwrap(), "done");
    }

    #[test]
    fn empty_output_becomes_the_hint() {
        let mut result: RemoteInvokeResult = HashMap::new();
        apply_photo_attachments(&mut result, &[photo_event("/photos/b.jpg")]);
        assert_eq!(
            result.get("photo_urls").unwrap(),
            &serde_json::json!(["/photos/b.jpg"])
        );
        assert!(result
            .get("output")
            .unwrap()
            .as_str()
            .unwrap()
            .starts_with("[attached photos: /photos/b.jpg"));
    }
}
