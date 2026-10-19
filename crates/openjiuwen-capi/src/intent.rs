//! Host-declared intent tools — legacy `ResourceManager::RegisterIntent`
//! parity.
//!
//! The original engine parsed the intent JSON into
//! `ToolFactory::intentConfigs_`, listed each intent as a tool
//! (`IntentCustomClient::GetToolList`) and executed it by forwarding the
//! assembled payload to the host (`ArktsWrapper::invoke("intentExecute", …)`
//! on OHOS, an explicit error elsewhere). This port keeps the same shape:
//! intents register as regular kernel tools whose `invoke` goes back to the
//! host through a C callback; the OHOS host trampoline bridges to ArkTS,
//! non-OHOS builds fail the call with the same "only support OHOS ArkTs"
//! message as the original.

use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;

use openjiuwen_core::common::TagMatchStrategy;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::runner::Runner;
use openjiuwen_core::tools::{Tool, ToolCard};

use crate::abi::OpenJiuwenJsonCallFn;

/// Optional ability-launch fields mirrored from the legacy `IntentConfig`.
/// Only the fields flagged as present on registration are forwarded.
#[derive(Clone)]
struct IntentEntry {
    name: String,
    description: String,
    input_schema: serde_json::Value,
    extras: serde_json::Value,
}

struct IntentState {
    registered_tools: Vec<String>,
}

fn intent_state() -> &'static Mutex<Option<IntentState>> {
    static STATE: OnceLock<Mutex<Option<IntentState>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

struct IntentTool {
    card: ToolCard,
    extras: serde_json::Value,
    execute_fn: OpenJiuwenJsonCallFn,
    userdata: *mut std::ffi::c_void,
}

// SAFETY: the host contract binds the callback + userdata for the process
// lifetime (same contract as the C tool callbacks).
unsafe impl Send for IntentTool {}
unsafe impl Sync for IntentTool {}

#[async_trait]
impl Tool for IntentTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Mirror IntentCustomClient::InvokeTool: intentName + intentParam,
        // then only the optional fields that were present at registration.
        let mut payload = serde_json::json!({});
        payload["intentName"] = serde_json::Value::String(self.card.name().to_string());
        payload["intentParam"] = inputs;
        if let Some(extras) = self.extras.as_object() {
            for (key, value) in extras {
                payload[key] = value.clone();
            }
        }
        let execute_fn = self.execute_fn;
        let userdata = crate::model_provider::SendUserData(self.userdata);
        let text = tokio::task::spawn_blocking(move || {
            crate::model_provider::call_host_blocking(execute_fn, userdata, &payload)
        })
            .await
            .map_err(|error| build_error(StatusCode::Error, format!("host call join failed: {error}")))?
            .map_err(|message| {
                build_error(StatusCode::Error, format!("intent execution failed: {message}"))
            })?;
        // The original wraps the raw host answer as a text result; an empty
        // answer becomes the generic success marker.
        Ok(serde_json::Value::String(
            if text.is_empty() { "Call intent tool finished".to_string() } else { text },
        ))
    }
}

fn intent_description(entry: &IntentEntry) -> String {
    if entry.description.is_empty() {
        format!("Open intent {}", entry.name)
    } else {
        entry.description.clone()
    }
}

/// Parse the legacy intent config (JSON array: `intentName` required,
/// `description` / `intentParam` / `bundleName` / `displayId` / `uris` /
/// `flags` optional) and (re-)register one tool per intent. Re-registration
/// replaces the previous tool set (idempotent).
pub fn register_intents(
    runtime: &crate::runtime::RuntimeInner,
    config: serde_json::Value,
    execute_fn: OpenJiuwenJsonCallFn,
    userdata: *mut std::ffi::c_void,
) -> Result<serde_json::Value, String> {
    let list = config
        .as_array()
        .ok_or_else(|| "intent config must be a JSON array".to_string())?;
    let mut entries: Vec<IntentEntry> = Vec::with_capacity(list.len());
    for item in list {
        let name = item
            .get("intentName")
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| "each intent requires a non-empty intentName".to_string())?
            .to_string();
        let description = item
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        // Legacy `intentParam` array becomes the input schema; an object is
        // accepted as-is (pre-built schema).
        let input_schema = match item.get("intentParam") {
            Some(serde_json::Value::Object(map)) => serde_json::Value::Object(map.clone()),
            Some(serde_json::Value::Array(items)) => serde_json::json!({ "items": items }),
            _ => serde_json::json!({}),
        };
        let mut extras = serde_json::json!({});
        for key in ["bundleName", "displayId", "uris", "flags"] {
            if let Some(value) = item.get(key) {
                if !value.is_null() {
                    extras[key] = value.clone();
                }
            }
        }
        entries.push(IntentEntry { name, description, input_schema, extras });
    }

    let mut state = intent_state().lock().expect("intent state lock poisoned");
    let manager = Runner::resource_mgr();
    let old_tools = state.as_ref().map(|s| s.registered_tools.clone()).unwrap_or_default();
    let registered: Vec<String> = runtime.runtime.block_on(async move {
        for name in &old_tools {
            let _ = manager
                .write()
                .await
                .remove_tool(name, &[], TagMatchStrategy::All, true);
        }
        let mut registered = Vec::new();
        for entry in &entries {
            let description = intent_description(entry);
            let card = ToolCard::new(&entry.name, &entry.name, &description)
                .with_params(entry.input_schema.clone());
            let tool = IntentTool {
                card,
                extras: entry.extras.clone(),
                execute_fn,
                userdata,
            };
            manager.write().await.add_tool(Arc::new(tool), false);
            registered.push(entry.name.clone());
        }
        registered
    });
    let count = registered.len();
    *state = Some(IntentState { registered_tools: registered });
    Ok(serde_json::json!({ "intentCount": count }))
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn echo_intent(
        _userdata: *mut std::ffi::c_void,
        request: OpenJiuwenJsonViewAlias,
    ) -> OpenJiuwenStringViewAlias {
        let text = std::str::from_utf8(std::slice::from_raw_parts(request.data, request.size))
            .unwrap_or_default();
        thread_local! {
            static BUFFER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        BUFFER.with(|cell| {
            *cell.borrow_mut() = format!("intent-echo:{text}");
            let stored = cell.borrow();
            OpenJiuwenStringViewAlias {
                data: stored.as_ptr(),
                size: stored.len(),
            }
        })
    }

    use crate::abi::{OpenJiuwenJsonView as OpenJiuwenJsonViewAlias, OpenJiuwenStringView as OpenJiuwenStringViewAlias};

    fn test_runtime() -> crate::runtime::RuntimeInner {
        crate::runtime::RuntimeInner::new(None as Option<&crate::abi::OpenJiuwenRuntimeOptions>)
            .expect("runtime creation failed")
    }

    #[test]
    fn intents_register_as_tools_and_invoke() {
        let config = serde_json::json!([
            {
                "intentName": "open_settings",
                "description": "Open the settings page",
                "intentParam": [{"name": "page", "type": "string"}],
                "bundleName": "com.example.settings",
                "uris": ["settings://main"],
            }
        ]);
        let summary =
            register_intents(&test_runtime(), config, echo_intent, std::ptr::null_mut()).unwrap();
        assert_eq!(summary["intentCount"], 1);

        let manager = Runner::resource_mgr();
        // spawn_blocking needs a runtime — drive the tool from one.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let tool = runtime
            .block_on(async { manager.read().await.get_tool("open_settings") })
            .expect("intent tool registered");
        assert_eq!(tool.card().description(), "Open the settings page");
        let result = runtime
            .block_on(tool.invoke(serde_json::json!({"page": "wifi"})))
            .expect("intent invoke succeeds");
        let text = result.as_str().unwrap();
        assert!(text.contains("intent-echo:"), "unexpected result: {text}");
        assert!(text.contains("open_settings"));
        assert!(text.contains("com.example.settings"));
    }

    #[test]
    fn intents_reject_missing_name() {
        let error = register_intents(
            &test_runtime(),
            serde_json::json!([{ "description": "no name" }]),
            echo_intent,
            std::ptr::null_mut(),
        );
        assert!(error.is_err());
    }
}
