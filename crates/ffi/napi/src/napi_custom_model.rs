//! ArkTS callback bridge for the core's transport-neutral custom-model SPI.
//!
//! ArkTS registers a submit callback (and optionally a cancel callback). A
//! model request is dispatched to that callback through a NAPI thread-safe
//! function. ArkTS returns normalized events with `emitCustomModelEvent`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::common::exception::{
    build_error, build_error_with_params, BaseError, StatusCode,
};
use openjiuwen_core::models::{CustomModelEvent, CustomModelEventSink, CustomModelRequest};

struct PendingCall {
    client_id: String,
    sink: CustomModelEventSink,
}

lazy_static::lazy_static! {
    static ref PENDING_CALLS: Mutex<HashMap<String, PendingCall>> =
        Mutex::new(HashMap::new());
}

fn install_pending(client_id: &str, call_id: &str, sink: CustomModelEventSink) {
    PENDING_CALLS.lock().unwrap().insert(
        call_id.to_string(),
        PendingCall {
            client_id: client_id.to_string(),
            sink,
        },
    );
}

fn remove_pending(call_id: &str) -> Option<PendingCall> {
    PENDING_CALLS.lock().unwrap().remove(call_id)
}

/// Bridge contract violations (malformed/unknown events) are deterministic:
/// retrying the same model call cannot repair them. Explicitly non-retriable
/// under the W4-B default flip.
fn bridge_contract_error(message: String) -> BaseError {
    build_error_with_params(
        StatusCode::ModelCallFailed,
        message,
        HashMap::from([("retriable".to_string(), serde_json::json!(false))]),
    )
}

/// Parse and route one ArkTS event. Kept outside the OHOS-gated surface so
/// event protocol behavior can be unit-tested on the host.
fn route_event(call_id: &str, event_type: &str, payload_json: &str) -> bool {
    let terminal = matches!(event_type, "completed" | "failed" | "cancelled");
    let sink = {
        let mut calls = PENDING_CALLS.lock().unwrap();
        if terminal {
            calls.remove(call_id).map(|entry| entry.sink)
        } else {
            calls.get(call_id).map(|entry| entry.sink.clone())
        }
    };
    let Some(sink) = sink else {
        return false;
    };

    let event = match event_type {
        "chunk" => match serde_json::from_str(payload_json) {
            Ok(chunk) => CustomModelEvent::Chunk(chunk),
            Err(error) => {
                remove_pending(call_id);
                CustomModelEvent::Failed(bridge_contract_error(format!(
                    "invalid custom model chunk JSON: {error}"
                )))
            }
        },
        "completed" => {
            let payload: serde_json::Value =
                serde_json::from_str(payload_json).unwrap_or(serde_json::Value::Null);
            CustomModelEvent::Completed {
                finish_reason: payload
                    .get("finish_reason")
                    .and_then(|value| value.as_str())
                    .map(ToOwned::to_owned),
            }
        }
        "failed" => {
            let payload: serde_json::Value =
                serde_json::from_str(payload_json).unwrap_or(serde_json::Value::Null);
            let message = payload
                .get("message")
                .and_then(|value| value.as_str())
                .unwrap_or("custom model call failed");
            CustomModelEvent::Failed(build_error(StatusCode::ModelCallFailed, message))
        }
        "cancelled" => {
            let payload: serde_json::Value =
                serde_json::from_str(payload_json).unwrap_or(serde_json::Value::Null);
            CustomModelEvent::Cancelled {
                reason: payload
                    .get("reason")
                    .and_then(|value| value.as_str())
                    .map(ToOwned::to_owned),
            }
        }
        other => {
            remove_pending(call_id);
            CustomModelEvent::Failed(bridge_contract_error(format!(
                "unknown custom model event type: {other}"
            )))
        }
    };
    sink(event);
    true
}

pub(crate) fn clear_custom_model_bridge() -> usize {
    let pending_count = {
        let mut calls = PENDING_CALLS.lock().unwrap();
        let count = calls.len();
        calls.clear();
        count
    };
    let handler_count = openjiuwen_core::models::clear_custom_models();
    pending_count + handler_count
}

#[cfg(target_env = "ohos")]
mod napi_custom_model_surface {
    use super::*;
    use crate::napi_helpers::{extract_string, napi_error_json, new_string};
    use crate::{
        c_void, napi_call_function, napi_call_threadsafe_function, napi_create_int32,
        napi_create_string_utf8, napi_create_threadsafe_function, napi_env, napi_get_global,
        napi_release_threadsafe_function, napi_status, napi_threadsafe_function_call_mode,
        napi_threadsafe_function_release_mode, napi_value, NapiThreadsafeFunction,
        NAPI_AUTO_LENGTH,
    };
    use openjiuwen_core::models::{register_custom_model, unregister_custom_model, CancelOutcome, CustomModelHandler};
    use std::os::raw::c_char;

    struct DispatchPayload {
        argument: String,
    }

    /// Core-side adapter for one ArkTS submit/cancel callback pair.
    struct NapiCustomModelHandler {
        client_id: String,
        submit_tsfn: NapiThreadsafeFunction,
        cancel_tsfn: Option<NapiThreadsafeFunction>,
    }

    impl Drop for NapiCustomModelHandler {
        fn drop(&mut self) {
            unsafe {
                let _ = napi_release_threadsafe_function(
                    self.submit_tsfn.0,
                    napi_threadsafe_function_release_mode::release,
                );
                if let Some(cancel) = self.cancel_tsfn {
                    let _ = napi_release_threadsafe_function(
                        cancel.0,
                        napi_threadsafe_function_release_mode::release,
                    );
                }
            }
        }
    }

    impl CustomModelHandler for NapiCustomModelHandler {
        fn submit(
            &self,
            request: CustomModelRequest,
            sink: CustomModelEventSink,
        ) -> Result<(), BaseError> {
            let call_id = request.call_id.clone();
            let request_json = serde_json::to_string(&request).map_err(|error| {
                // Deterministic serialization failure: retrying cannot help.
                bridge_contract_error(format!(
                    "failed to serialize custom model request: {error}"
                ))
            })?;
            install_pending(&self.client_id, &call_id, sink);
            if !enqueue(self.submit_tsfn, request_json) {
                remove_pending(&call_id);
                return Err(build_error(
                    StatusCode::ModelCallFailed,
                    "failed to dispatch custom model request to ArkTS",
                ));
            }
            Ok(())
        }

        fn cancel(&self, call_id: &str) -> Result<CancelOutcome, BaseError> {
            let existed = remove_pending(call_id).is_some();
            match self.cancel_tsfn {
                Some(tsfn) if enqueue(tsfn, call_id.to_string()) => Ok(CancelOutcome::Accepted),
                Some(_) => Err(build_error(
                    StatusCode::ModelCallFailed,
                    "failed to dispatch custom model cancellation to ArkTS",
                )),
                None if existed => Ok(CancelOutcome::Unsupported),
                None => Ok(CancelOutcome::AlreadyFinished),
            }
        }
    }

    fn enqueue(tsfn: NapiThreadsafeFunction, argument: String) -> bool {
        let raw = Box::into_raw(Box::new(DispatchPayload { argument }));
        let status = unsafe {
            napi_call_threadsafe_function(
                tsfn.0,
                raw as *mut c_void,
                napi_threadsafe_function_call_mode::nonblocking,
            )
        };
        if status == napi_status::ok {
            true
        } else {
            unsafe {
                drop(Box::from_raw(raw));
            }
            false
        }
    }

    unsafe extern "C" fn dispatch_call_js_cb(
        env: napi_env,
        js_callback: napi_value,
        _context: *mut c_void,
        data: *mut c_void,
    ) {
        if data.is_null() {
            return;
        }
        let payload = Box::from_raw(data as *mut DispatchPayload);
        let argument = make_string(env, &payload.argument);
        let mut global = std::ptr::null_mut();
        let mut result = std::ptr::null_mut();
        let _ = napi_get_global(env, &mut global);
        let argv = [argument];
        let status = napi_call_function(
            env,
            global,
            js_callback,
            argv.len(),
            argv.as_ptr(),
            &mut result,
        );
        if status != napi_status::ok {
            log::error!("custom model ArkTS callback threw or could not be called");
        }
    }

    unsafe fn make_string(env: napi_env, value: &str) -> napi_value {
        let mut out = std::ptr::null_mut();
        let bytes = value.as_bytes();
        let _ =
            napi_create_string_utf8(env, bytes.as_ptr() as *const c_char, bytes.len(), &mut out);
        out
    }

    unsafe fn make_int32(env: napi_env, value: i32) -> napi_value {
        let mut out = std::ptr::null_mut();
        let _ = napi_create_int32(env, value, &mut out);
        out
    }

    unsafe fn create_dispatch_tsfn(
        env: napi_env,
        callback: napi_value,
        resource_name: &'static [u8],
    ) -> Option<NapiThreadsafeFunction> {
        let mut tsfn = std::ptr::null_mut();
        let mut async_resource_name = std::ptr::null_mut();
        let _ = napi_create_string_utf8(
            env,
            resource_name.as_ptr() as *const c_char,
            NAPI_AUTO_LENGTH,
            &mut async_resource_name,
        );
        let status = napi_create_threadsafe_function(
            env,
            callback,
            std::ptr::null_mut(),
            async_resource_name,
            0,
            1,
            std::ptr::null_mut(),
            None,
            std::ptr::null_mut(),
            dispatch_call_js_cb,
            &mut tsfn,
        );
        (status == napi_status::ok).then_some(NapiThreadsafeFunction(tsfn))
    }

    pub unsafe extern "C" fn register_custom_model_cb(
        env: napi_env,
        info: crate::napi_callback_info,
    ) -> napi_value {
        let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
        let mut argc = argv.len();
        let status = crate::napi_get_cb_info(
            env,
            info,
            &mut argc,
            argv.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if status != napi_status::ok || argc < 2 {
            return napi_error_json(
                env,
                "registerCustomModel requires (clientId, submit, cancel?)",
                120100,
            );
        }

        let client_id = extract_string(env, argv[0]);
        let Some(submit_tsfn) =
            create_dispatch_tsfn(env, argv[1], b"openjiuwen_custom_model_submit\0")
        else {
            return napi_error_json(env, "failed to create custom model submit callback", 120100);
        };
        let cancel_tsfn = if argc >= 3 {
            create_dispatch_tsfn(env, argv[2], b"openjiuwen_custom_model_cancel\0")
        } else {
            None
        };
        let handler = Arc::new(NapiCustomModelHandler {
            client_id: client_id.clone(),
            submit_tsfn,
            cancel_tsfn,
        });
        match register_custom_model(client_id.clone(), handler) {
            Ok(()) => new_string(env, &format!("registered_{client_id}")),
            Err(error) => napi_error_json(env, error.message(), error.code()),
        }
    }

    pub unsafe extern "C" fn emit_custom_model_event_cb(
        env: napi_env,
        info: crate::napi_callback_info,
    ) -> napi_value {
        let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
        let mut argc = argv.len();
        let status = crate::napi_get_cb_info(
            env,
            info,
            &mut argc,
            argv.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if status != napi_status::ok || argc < 3 {
            return make_int32(env, 0);
        }
        let call_id = extract_string(env, argv[0]);
        let event_type = extract_string(env, argv[1]);
        let payload_json = extract_string(env, argv[2]);
        make_int32(
            env,
            i32::from(route_event(&call_id, &event_type, &payload_json)),
        )
    }

    pub unsafe extern "C" fn unregister_custom_model_cb(
        env: napi_env,
        info: crate::napi_callback_info,
    ) -> napi_value {
        let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
        let mut argc = argv.len();
        let status = crate::napi_get_cb_info(
            env,
            info,
            &mut argc,
            argv.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if status != napi_status::ok || argc < 1 {
            return make_int32(env, 0);
        }
        let client_id = extract_string(env, argv[0]);
        PENDING_CALLS
            .lock()
            .unwrap()
            .retain(|_, pending| pending.client_id != client_id);
        make_int32(env, i32::from(unregister_custom_model(&client_id)))
    }
}

#[cfg(target_env = "ohos")]
pub fn custom_model_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    macro_rules! method {
        ($name:literal, $callback:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name, "\0").as_ptr() as *const std::os::raw::c_char,
                name: std::ptr::null_mut(),
                method: Some($callback),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        // B01: 自定义模型桥属 `models` 域 ⇒ 加 `model` 前缀（spec §3）。
        method!(
            "modelRegisterCustom",
            napi_custom_model_surface::register_custom_model_cb
        ),
        method!(
            "modelEmitCustomEvent",
            napi_custom_model_surface::emit_custom_model_event_cb
        ),
        method!(
            "modelUnregisterCustom",
            napi_custom_model_surface::unregister_custom_model_cb
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::models::{AssistantMessageChunk};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn routes_chunk_and_terminal() {
        let count = Arc::new(AtomicUsize::new(0));
        let count_for_sink = count.clone();
        install_pending(
            "mock",
            "call-1",
            Arc::new(move |event| {
                if matches!(event, CustomModelEvent::Chunk(_)) {
                    count_for_sink.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );
        let chunk = serde_json::to_string(&AssistantMessageChunk {
            content: Some("fixed".to_string()),
            ..AssistantMessageChunk::empty()
        })
        .unwrap();
        assert!(route_event("call-1", "chunk", &chunk));
        assert!(route_event(
            "call-1",
            "completed",
            r#"{"finish_reason":"stop"}"#
        ));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(!route_event("call-1", "chunk", &chunk));
    }
}
