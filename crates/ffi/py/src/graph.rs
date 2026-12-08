//! Graph helpers.

use pyo3::prelude::*;
use serde_json::json;

#[pyfunction]
fn create_state(step: i64) -> String {
    json!({"step": step}).to_string()
}

#[pyfunction]
fn create_serializer() -> String {
    "json".to_string()
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(create_state, m)?)?;
    m.add_function(wrap_pyfunction!(create_serializer, m)?)?;
    Ok(())
}
