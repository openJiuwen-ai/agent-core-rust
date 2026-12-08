//! Memory graph prompt helpers.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

#[pyfunction]
#[pyo3(signature = (language, max_len=64))]
fn ensure_valid_language(language: &str, max_len: usize) -> PyResult<String> {
    openjiuwen_core::memory::graph::ensure_valid_language(language, max_len)
        .map(|_| language.to_string())
        .map_err(|e| PyValueError::new_err(format!("{e}")))
}

#[pyfunction]
#[pyo3(signature = (language, history, content, source_description=None))]
fn get_formatting_kwargs(
    language: &str,
    history: &str,
    content: &str,
    source_description: Option<&str>,
) -> PyResult<String> {
    let table = openjiuwen_core::memory::graph::language_table(language)
        .ok_or_else(|| PyValueError::new_err(format!("unsupported language: {language}")))?;
    let kwargs = openjiuwen_core::memory::graph::get_formatting_kwargs(
        source_description,
        None,
        history,
        content,
        table,
    );
    serde_json::to_string(&kwargs)
        .map_err(|e| PyValueError::new_err(format!("serialize formatting kwargs: {e}")))
}

#[pyfunction]
#[pyo3(signature = (language="en"))]
fn format_relation_definitions(language: &str) -> PyResult<String> {
    let table = openjiuwen_core::memory::graph::language_table(language)
        .ok_or_else(|| PyValueError::new_err(format!("unsupported language: {language}")))?;
    Ok(openjiuwen_core::memory::graph::format_relation_definitions(
        &[], table,
    ))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(ensure_valid_language, m)?)?;
    m.add_function(wrap_pyfunction!(get_formatting_kwargs, m)?)?;
    m.add_function(wrap_pyfunction!(format_relation_definitions, m)?)?;
    Ok(())
}
