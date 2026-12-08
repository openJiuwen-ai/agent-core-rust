//! Sys-operation helpers.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

const SESSION_PLACEHOLDER: &str = "{session_id}";

#[pyfunction]
#[pyo3(signature = (isolation_prefix, container_scope, custom_id, launcher_type="pre_deploy", sandbox_type="aio"))]
fn generate_isolation_key_template(
    isolation_prefix: Option<&str>,
    container_scope: &str,
    custom_id: Option<&str>,
    launcher_type: &str,
    sandbox_type: &str,
) -> PyResult<String> {
    let prefix = isolation_prefix
        .filter(|p| !p.is_empty())
        .map(|p| format!("{p}_"))
        .unwrap_or_default();
    let scope = container_scope.to_lowercase();
    let identity = match scope.as_str() {
        "system" => "system".to_string(),
        "custom" => match custom_id.filter(|c| !c.is_empty()) {
            Some(custom) => custom.to_string(),
            None => {
                return Err(PyValueError::new_err(
                    "container_scope is CUSTOM but custom_id is None",
                ))
            }
        },
        "session" => SESSION_PLACEHOLDER.to_string(),
        _ => "default".to_string(),
    };
    Ok(format!(
        "{scope}_{launcher_type}_{sandbox_type}_{prefix}{identity}"
    ))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(generate_isolation_key_template, m)?)?;
    Ok(())
}
