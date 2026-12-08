//! Session-related Python bindings.

use std::collections::HashMap;
use std::sync::Arc;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::Value;

/// `build_key(parts)` — join checkpoint key parts with `:`.
#[pyfunction]
fn build_key(parts: Vec<String>) -> String {
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    openjiuwen_core::store::checkpoint::build_key(&refs)
}

/// `build_key_with_namespace(session_id, namespace, entity_id, suffixes)`.
#[pyfunction]
fn build_key_with_namespace(
    session_id: &str,
    namespace: &str,
    entity_id: &str,
    suffixes: Vec<String>,
) -> String {
    let refs: Vec<&str> = suffixes.iter().map(String::as_str).collect();
    openjiuwen_core::store::checkpoint::build_key_with_namespace(
        session_id, namespace, entity_id, &refs,
    )
}

/// `create_agent_session(session_id=None, agent_id=None) -> session_id`.
#[pyfunction]
#[pyo3(signature = (session_id=None, agent_id=None))]
fn create_agent_session(session_id: Option<&str>, agent_id: Option<&str>) -> String {
    let session = openjiuwen_core::session::create_agent_session(session_id, agent_id);
    session.get_session_id().to_string()
}

/// `create_workflow_session(session_id=None) -> session_id`.
#[pyfunction]
#[pyo3(signature = (session_id=None))]
fn create_workflow_session(session_id: Option<&str>) -> String {
    let id = session_id
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let _ = openjiuwen_core::session::create_workflow_session(Some(&id));
    id
}

/// `create_agent_team_session(session_id=None, envs=None, team_id=None, source_metadata=True)`.
#[pyfunction]
#[pyo3(signature = (session_id=None, envs_json=None, team_id=None, source_metadata=true))]
fn create_agent_team_session(
    session_id: Option<&str>,
    envs_json: Option<&str>,
    team_id: Option<&str>,
    source_metadata: bool,
) -> PyResult<String> {
    let envs: Option<HashMap<String, Value>> = match envs_json {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(text)
            .map_err(|e| PyValueError::new_err(format!("envs_json: {e}")))?,
        _ => None,
    };
    let session = openjiuwen_core::session::create_agent_team_session(
        session_id,
        envs.as_ref(),
        team_id,
        source_metadata,
    );
    Ok(session.get_session_id().to_string())
}

/// `get_current_session() -> session_id | None`.
#[pyfunction]
fn get_current_session() -> Option<String> {
    openjiuwen_core::session::get_current_session()
        .map(|session| session.get_session_id().to_string())
}

/// Bind a session id to the current thread (Python `with_session` primitive).
#[pyfunction]
fn with_session(session_id: &str) -> String {
    let session = openjiuwen_core::session::Session::new(Some(session_id));
    openjiuwen_core::session::set_current_session(Some(Arc::new(session)));
    session_id.to_string()
}

/// Clear the thread-bound session.
#[pyfunction]
fn clear_current_session() {
    openjiuwen_core::session::clear_current_session();
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(build_key, m)?)?;
    m.add_function(wrap_pyfunction!(build_key_with_namespace, m)?)?;
    m.add_function(wrap_pyfunction!(create_agent_session, m)?)?;
    m.add_function(wrap_pyfunction!(create_workflow_session, m)?)?;
    m.add_function(wrap_pyfunction!(create_agent_team_session, m)?)?;
    m.add_function(wrap_pyfunction!(get_current_session, m)?)?;
    m.add_function(wrap_pyfunction!(with_session, m)?)?;
    m.add_function(wrap_pyfunction!(clear_current_session, m)?)?;
    Ok(())
}
