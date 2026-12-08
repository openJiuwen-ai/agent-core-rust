//! Multi-agent helpers.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::Value;

use openjiuwen_core::multi_agent::TeamCard;

/// `make_team_session(card, message) -> session_id`.
#[pyfunction]
fn make_team_session(card_json: &str, message_json: &str) -> PyResult<String> {
    let card: TeamCard = serde_json::from_str(card_json)
        .map_err(|e| PyValueError::new_err(format!("card_json: {e}")))?;
    let message: Value = serde_json::from_str(message_json)
        .map_err(|e| PyValueError::new_err(format!("message_json: {e}")))?;
    let session = openjiuwen_core::multi_agent::teams::make_team_session(&card, &message);
    Ok(session.get_session_id().to_string())
}

/// `extract_handoff_signal(result)` — JSON in, JSON signal or `None`.
#[pyfunction]
fn extract_handoff_signal(result_json: &str) -> PyResult<Option<String>> {
    let result: Value = serde_json::from_str(result_json)
        .map_err(|e| PyValueError::new_err(format!("result_json: {e}")))?;
    match openjiuwen_core::multi_agent::teams::extract_handoff_signal(&result, None) {
        Some(signal) => serde_json::to_string(&signal)
            .map(Some)
            .map_err(|e| PyValueError::new_err(format!("serialize handoff signal: {e}"))),
        None => Ok(None),
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(extract_handoff_signal, m)?)?;
    m.add_function(wrap_pyfunction!(make_team_session, m)?)?;
    Ok(())
}
