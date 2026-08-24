use async_trait::async_trait;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::foundation::tool::tool_card::{Tool, ToolCard};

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

#[async_trait]
impl Tool for CallbackTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Use block_in_place so tokio can spawn another thread while we block on Python GIL
        tokio::task::block_in_place(|| {
            Python::with_gil(|py| {
                let py_inputs = crate::json_value_to_pydict(py, &inputs);

                let result = self
                    .callback
                    .call1(py, (py_inputs,))
                    .map_err(|e| build_error(StatusCode::ToolExecutionError, e.to_string()))?;

                Ok(crate::pyvalue_result_to_json(py, result.as_ref(py)))
            })
        })
    }
}
