use async_trait::async_trait;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::tools::{Tool, ToolCard};

/// CallbackTool — wraps a Python callable as a Rust Tool.
///
/// When the Rust ReAct loop calls `ability_manager.execute()`, it invokes
/// this tool's `invoke()` method, which acquires the Python GIL and calls
/// back into the Python callable (e.g. bash_execute, browser_search).
pub struct CallbackTool {
    card: ToolCard,
    callback: Py<PyAny>,
}

impl CallbackTool {
    pub fn new(card: ToolCard, callback: Py<PyAny>) -> Self {
        Self { card, callback }
    }
}

fn call_python(
    callback: &Py<PyAny>,
    inputs: &serde_json::Value,
) -> Result<serde_json::Value, BaseError> {
    Python::with_gil(|py| {
        let py_inputs = crate::json_value_to_pydict(py, inputs);
        let result = callback
            .call1(py, (py_inputs,))
            .map_err(|e| build_error(StatusCode::ToolExecutionError, e.to_string()))?;
        Ok(crate::pyvalue_result_to_json(py, result.as_ref(py)))
    })
}

#[async_trait]
impl Tool for CallbackTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                // Clone the GIL-bound handle before moving it to the blocking
                // pool; `Py<PyAny>` is Send, and the callback runs with a
                // fresh GIL acquisition on the blocking thread.
                let callback = Python::with_gil(|py| self.callback.clone_ref(py));
                handle
                    .spawn_blocking(move || call_python(&callback, &inputs))
                    .await
                    .map_err(|e| {
                        build_error(
                            StatusCode::ToolExecutionError,
                            format!("Python tool callback join failed: {e}"),
                        )
                    })?
            }
            Err(_) => call_python(&self.callback, &inputs),
        }
    }
}
