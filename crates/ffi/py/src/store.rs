//! Store helpers: query-expression AST and checkpoint access.
//!
//! The Python query DSL returns `QueryExpr` objects. At the FFI boundary we
//! carry the same information as a JSON AST; Python wrappers in
//! `openjiuwen_py` re-hydrate it into operator-overloaded objects.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Value};

fn parse(value_json: &str) -> PyResult<Value> {
    serde_json::from_str(value_json)
        .map_err(|e| PyValueError::new_err(format!("value_json: {e}")))
}

fn comparison(op: &str, field: &str, value: Value) -> String {
    json!({"operator": op, "field": field, "value": value}).to_string()
}

#[pyfunction]
fn eq(field: &str, value_json: &str) -> PyResult<String> {
    Ok(comparison("==", field, parse(value_json)?))
}

#[pyfunction]
fn ne(field: &str, value_json: &str) -> PyResult<String> {
    Ok(comparison("!=", field, parse(value_json)?))
}

#[pyfunction]
fn gt(field: &str, value_json: &str) -> PyResult<String> {
    Ok(comparison(">", field, parse(value_json)?))
}

#[pyfunction]
fn gte(field: &str, value_json: &str) -> PyResult<String> {
    Ok(comparison(">=", field, parse(value_json)?))
}

#[pyfunction]
fn lt(field: &str, value_json: &str) -> PyResult<String> {
    Ok(comparison("<", field, parse(value_json)?))
}

#[pyfunction]
fn lte(field: &str, value_json: &str) -> PyResult<String> {
    Ok(comparison("<=", field, parse(value_json)?))
}

#[pyfunction]
fn in_list(field: &str, values_json: &str) -> PyResult<String> {
    Ok(comparison("in", field, parse(values_json)?))
}

#[pyfunction]
fn is_null(field: &str) -> String {
    json!({"operator": "is null", "field": field}).to_string()
}

#[pyfunction]
fn is_not_null(field: &str) -> String {
    json!({"operator": "is not null", "field": field}).to_string()
}

#[pyfunction]
fn json_key(field: &str, key: &str) -> String {
    json!({"operator": "json_key", "field": field, "key": key}).to_string()
}

#[pyfunction]
fn array_index(field: &str, index: i64) -> String {
    json!({"operator": "array_index", "field": field, "index": index}).to_string()
}

#[pyfunction]
fn filter_user(user_ids_json: &str) -> PyResult<String> {
    Ok(comparison("in", "user_id", parse(user_ids_json)?))
}

#[pyfunction]
fn wildcard_match(field: &str, pattern: &str) -> String {
    json!({"operator": "like", "field": field, "value": pattern}).to_string()
}

#[pyfunction]
fn chain_filters(filters_json: Vec<String>) -> PyResult<String> {
    let mut filters = Vec::with_capacity(filters_json.len());
    for text in filters_json {
        filters.push(parse(&text)?);
    }
    Ok(json!({"operator": "and", "filters": filters}).to_string())
}

/// `checkpoint_get_default()` — opaque handle name for the default checkpointer.
#[pyfunction]
fn checkpoint_get_default() -> String {
    "default".to_string()
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    for f in [
        wrap_pyfunction!(eq, m)?,
        wrap_pyfunction!(ne, m)?,
        wrap_pyfunction!(gt, m)?,
        wrap_pyfunction!(gte, m)?,
        wrap_pyfunction!(lt, m)?,
        wrap_pyfunction!(lte, m)?,
        wrap_pyfunction!(in_list, m)?,
        wrap_pyfunction!(is_null, m)?,
        wrap_pyfunction!(is_not_null, m)?,
        wrap_pyfunction!(json_key, m)?,
        wrap_pyfunction!(array_index, m)?,
        wrap_pyfunction!(filter_user, m)?,
        wrap_pyfunction!(wildcard_match, m)?,
        wrap_pyfunction!(chain_filters, m)?,
        wrap_pyfunction!(checkpoint_get_default, m)?,
    ] {
        m.add_function(f)?;
    }
    Ok(())
}
