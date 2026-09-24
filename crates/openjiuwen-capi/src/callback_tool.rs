use std::ffi::c_void;
use std::sync::Arc;

use async_trait::async_trait;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::foundation::tool::tool_card::{Tool, ToolCard};

use crate::abi::{
    take_owned_json, OpenJiuwenError, OpenJiuwenJsonView, OpenJiuwenOwnedJson,
    OpenJiuwenToolCallbacks, STATUS_OK,
};

struct CallbackState {
    userdata: *mut c_void,
    invoke: crate::abi::OpenJiuwenToolInvokeFn,
    destroy: Option<crate::abi::OpenJiuwenUserdataDestroyFn>,
}

unsafe impl Send for CallbackState {}
unsafe impl Sync for CallbackState {}

impl Drop for CallbackState {
    fn drop(&mut self) {
        if let Some(destroy) = self.destroy {
            unsafe { destroy(self.userdata) };
        }
    }
}

pub struct CallbackTool {
    card: ToolCard,
    state: Arc<CallbackState>,
}

impl CallbackTool {
    pub fn new(card: ToolCard, callbacks: OpenJiuwenToolCallbacks) -> Result<Self, String> {
        let invoke = callbacks
            .invoke
            .ok_or_else(|| "tool callback invoke function is null".to_string())?;
        Ok(Self {
            card,
            state: Arc::new(CallbackState {
                userdata: callbacks.userdata,
                invoke,
                destroy: callbacks.destroy,
            }),
        })
    }
}

#[async_trait]
impl Tool for CallbackTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        let bytes = serde_json::to_vec(&inputs)
            .map_err(|e| build_error(StatusCode::ToolExecutionError, e.to_string()))?;
        let input = OpenJiuwenJsonView {
            data: bytes.as_ptr(),
            size: bytes.len(),
        };
        let mut output = OpenJiuwenOwnedJson::default();
        let mut error = OpenJiuwenError::default();
        let status =
            unsafe { (self.state.invoke)(self.state.userdata, input, &mut output, &mut error) };

        if status != STATUS_OK {
            let message = unsafe {
                if error.message.data.is_null() {
                    format!("C/C++ tool callback failed with status {status}")
                } else {
                    let slice = std::slice::from_raw_parts(error.message.data, error.message.size);
                    String::from_utf8_lossy(slice).into_owned()
                }
            };
            unsafe { crate::abi::clear_error(&mut error) };
            unsafe { crate::abi::free_owned_json(&mut output) };
            return Err(build_error(StatusCode::ToolExecutionError, message));
        }

        let output = unsafe { take_owned_json(&mut output) };
        unsafe { crate::abi::clear_error(&mut error) };
        if output.is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_slice(&output).map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!("C/C++ tool callback returned invalid JSON: {e}"),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestState {
        calls: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
    }

    unsafe extern "C" fn invoke(
        userdata: *mut c_void,
        inputs: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let state = &*(userdata as *const TestState);
        state.calls.fetch_add(1, Ordering::SeqCst);
        let input = std::slice::from_raw_parts(inputs.data, inputs.size);
        let input: serde_json::Value = serde_json::from_slice(input).unwrap();
        *output = crate::abi::owned_json(&serde_json::json!({"echo": input})).unwrap();
        STATUS_OK
    }

    unsafe extern "C" fn destroy(userdata: *mut c_void) {
        let state = Box::from_raw(userdata as *mut TestState);
        state.drops.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn callback_tool_roundtrip_and_destroy() {
        let calls = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(TestState {
            calls: calls.clone(),
            drops: drops.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenToolCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
            userdata,
            invoke: Some(invoke),
            destroy: Some(destroy),
        };
        let tool = CallbackTool::new(ToolCard::new("echo", "echo", "echo"), callbacks).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime
            .block_on(tool.invoke(serde_json::json!({"value": 7})))
            .unwrap();
        assert_eq!(result, serde_json::json!({"echo": {"value": 7}}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        drop(tool);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}
