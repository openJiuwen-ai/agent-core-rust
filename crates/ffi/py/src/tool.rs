//! Tool helpers: client-execution detection and result normalization.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Value};

fn parse(text: &str) -> PyResult<Value> {
    serde_json::from_str(text).map_err(|e| PyValueError::new_err(format!("json: {e}")))
}

#[pyfunction]
fn is_client_tool(card_json: &str) -> PyResult<bool> {
    let card = parse(card_json)?;
    let execution = card
        .get("execution")
        .or_else(|| card.get("properties").and_then(|p| p.get("execution")));
    Ok(execution.and_then(Value::as_str) == Some("client"))
}

#[pyfunction]
#[pyo3(signature = (result_json, tool_name=None))]
fn default_client_output(result_json: &str, tool_name: Option<&str>) -> PyResult<String> {
    let result = parse(result_json)?;
    let content = result
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let failed = result
        .get("failed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut data = json!({"content": content});
    if let Some(value) = result.get("data") {
        data["result"] = value.clone();
    }
    let output = if failed {
        let status = result
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("error");
        data["status"] = json!(status);
        json!({
            "success": false,
            "data": data,
            "error": format!("{} failed: {}", tool_name.unwrap_or("client tool"), content),
        })
    } else {
        json!({"success": true, "data": data})
    };
    Ok(output.to_string())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(is_client_tool, m)?)?;
    m.add_function(wrap_pyfunction!(default_client_output, m)?)?;
    Ok(())
}
