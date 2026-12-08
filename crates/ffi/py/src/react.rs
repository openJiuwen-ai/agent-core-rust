//! Interrupt helpers mirrored from `openjiuwen.core.single_agent.interrupt`.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Map, Value};

const APPROVAL_KINDS: &[&str] = &[
    "",
    "permission",
    "confirm",
    "team_tool_approval",
    "skill_authorization",
    "skill_evolution_approval",
];

fn parse(text: &str) -> PyResult<Value> {
    serde_json::from_str(text).map_err(|e| PyValueError::new_err(format!("json: {e}")))
}

#[pyfunction]
fn is_approval_kind(kind: &str) -> bool {
    APPROVAL_KINDS.contains(&kind)
}

fn parse_approval_text(text: &str) -> (bool, bool, String) {
    let word = text.trim();
    let lowered = word.to_lowercase();
    if ["a", "always", "allow_always"].contains(&lowered.as_str()) {
        return (true, true, String::new());
    }
    if ["y", "yes", "ok", "approve", "true", "1", "allow", "allow_once"]
        .contains(&lowered.as_str())
    {
        return (true, false, String::new());
    }
    if ["n", "no", "deny", "reject"].contains(&lowered.as_str()) {
        return (false, false, String::new());
    }
    (false, false, word.to_string())
}

#[pyfunction]
#[pyo3(signature = (kind, approved=None, remember=false, feedback="", text=None))]
fn interrupt_answer(
    kind: &str,
    approved: Option<bool>,
    remember: bool,
    feedback: &str,
    text: Option<&str>,
) -> PyResult<String> {
    if approved.is_some() && !is_approval_kind(kind) {
        return Err(PyValueError::new_err(format!(
            "interrupts of kind {kind:?} are not approvals; answer them with text"
        )));
    }
    if approved.is_none() && text.is_none() {
        return Err(PyValueError::new_err("pass approved= or text="));
    }
    if !is_approval_kind(kind) {
        return Ok(json!(text.unwrap_or_default()).to_string());
    }

    if kind == "skill_authorization" {
        let mut approved = approved;
        let mut remember = remember;
        if approved.is_none() {
            let action = text.unwrap_or_default().trim().to_lowercase();
            if ["approve_once", "approve_session", "continue_without_overlay"]
                .contains(&action.as_str())
            {
                return Ok(json!({"action": action}).to_string());
            }
            let parsed = parse_approval_text(text.unwrap_or_default());
            approved = Some(parsed.0);
            remember = parsed.1;
        }
        if !approved.unwrap_or(false) {
            return Ok(json!({"action": "reject"}).to_string());
        }
        let action = if remember {
            "approve_session"
        } else {
            "approve_once"
        };
        return Ok(json!({"action": action}).to_string());
    }

    let mut approved = approved;
    let mut remember = remember;
    let mut feedback = feedback.to_string();
    if approved.is_none() {
        let parsed = parse_approval_text(text.unwrap_or_default());
        approved = Some(parsed.0);
        remember = parsed.1;
        if feedback.is_empty() {
            feedback = parsed.2;
        }
    }
    let approved = approved.unwrap_or(false);

    if kind == "skill_evolution_approval" {
        if approved {
            let action = if remember { "allow_always" } else { "allow_once" };
            return Ok(json!({"action": action}).to_string());
        }
        return Ok(json!({"action": "reject", "feedback": feedback}).to_string());
    }

    let mut answer = json!({
        "approved": approved,
        "feedback": if approved { String::new() } else { feedback },
        "auto_confirm": approved && remember,
    });
    if approved && remember {
        answer["persist_allow"] = json!(false);
    }
    Ok(answer.to_string())
}

#[pyfunction]
fn interrupt_kind_of(request_json: &str) -> PyResult<String> {
    let request = parse(request_json)?;
    let kind = request
        .get("interrupt_kind")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            request
                .get("metadata")
                .and_then(|m| m.get("interrupt_kind"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default();
    Ok(kind.to_string())
}

fn pending_from_entry(call_id: &str, entry: &Value, out: &mut Vec<Value>) {
    if let Some(requests) = entry.get("interrupt_requests").and_then(Value::as_object) {
        for (key, request) in requests {
            let interrupt_id = request
                .get("interrupt_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let kind = request
                .get("interrupt_kind")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    request
                        .get("metadata")
                        .and_then(|m| m.get("interrupt_kind"))
                        .and_then(Value::as_str)
                })
                .unwrap_or_default();
            out.push(json!({
                "interrupt_id": interrupt_id,
                "tool_call_id": if key.is_empty() { call_id } else { key },
                "interrupt_kind": kind,
            }));
        }
    }
}

#[pyfunction]
fn pending_interrupts(state_json: &str) -> PyResult<String> {
    let state = parse(state_json)?;
    let mut out = Vec::new();
    match state.get("interrupted_tools") {
        Some(Value::Object(map)) => {
            for (call_id, entry) in map {
                pending_from_entry(call_id, entry, &mut out);
            }
        }
        Some(Value::Array(entries)) => {
            for entry in entries {
                let call_id = entry
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                pending_from_entry(call_id, entry, &mut out);
            }
        }
        _ => {}
    }
    Ok(json!(out).to_string())
}

#[pyfunction]
fn match_answers(input_json: &str, pending_json: &str) -> PyResult<String> {
    let input = parse(input_json)?;
    let pending = parse(pending_json)?;
    let by_interrupt = input
        .get("interrupt_answers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let by_call = input
        .get("user_inputs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let mut answers = Map::new();
    let mut call_ids = std::collections::HashSet::new();
    let pending = pending.as_array().cloned().unwrap_or_default();
    for item in &pending {
        let interrupt_id = item
            .get("interrupt_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let call_id = item
            .get("tool_call_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        call_ids.insert(call_id.to_string());
        if let Some(value) = by_interrupt.get(interrupt_id) {
            answers.insert(interrupt_id.to_string(), value.clone());
        } else if let Some(value) = by_call.get(call_id) {
            answers.insert(interrupt_id.to_string(), value.clone());
        }
    }
    let interrupt_ids: std::collections::HashSet<&str> = pending
        .iter()
        .filter_map(|p| p.get("interrupt_id").and_then(Value::as_str))
        .collect();
    let unmatched: Vec<&String> = by_call
        .keys()
        .filter(|key| !call_ids.contains(key.as_str()) && !interrupt_ids.contains(key.as_str()))
        .collect();
    Ok(json!({"answers": answers, "unmatched": unmatched}).to_string())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(is_approval_kind, m)?)?;
    m.add_function(wrap_pyfunction!(interrupt_answer, m)?)?;
    m.add_function(wrap_pyfunction!(interrupt_kind_of, m)?)?;
    m.add_function(wrap_pyfunction!(pending_interrupts, m)?)?;
    m.add_function(wrap_pyfunction!(match_answers, m)?)?;
    Ok(())
}
