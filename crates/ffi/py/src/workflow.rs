//! Workflow helpers.

use pyo3::prelude::*;

#[pyfunction]
fn generate_workflow_key(workflow_id: &str, workflow_version: &str) -> String {
    openjiuwen_core::workflow::generate_workflow_key(workflow_id, workflow_version)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(generate_workflow_key, m)?)?;
    Ok(())
}
