//! Context-engine helpers.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Value};

/// `request_usage_from_metadata(usage)` — provider cache-usage fields.
#[pyfunction]
fn request_usage_from_metadata(metadata_json: &str) -> PyResult<String> {
    let usage: Value = if metadata_json.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(metadata_json)
            .map_err(|e| PyValueError::new_err(format!("metadata_json: {e}")))?
    };
    let number = |key: &str| usage.get(key).and_then(Value::as_i64);
    let input_tokens = number("input_tokens");
    let cache_read_tokens = number("cache_read_tokens")
        .or_else(|| number("cache_tokens").filter(|tokens| *tokens != 0));
    let cache_miss_tokens = number("cache_miss_tokens");
    let cache_write_tokens = number("cache_write_tokens");
    Ok(json!({
        "input_tokens": input_tokens,
        "cache_read_tokens": cache_read_tokens,
        "cache_miss_tokens": cache_miss_tokens,
        "cache_write_tokens": cache_write_tokens,
    })
    .to_string())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(request_usage_from_metadata, m)?)?;
    Ok(())
}
