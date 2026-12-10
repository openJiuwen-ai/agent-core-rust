//! Shared FFI helpers: Python ⇄ JSON value bridges, error mapping, blocking
//! calls on the shared runtime, and small argument parsers.

use std::future::Future;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyString;
use serde_json::Value;

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::common::TagMatchStrategy;

use crate::runtime::runtime;

/// Map a core [`BaseError`] to the Python `BaseError` exception.
pub fn err(error: BaseError) -> PyErr {
    crate::common::base_error_to_py(&error)
}

/// Run a future on the shared runtime with the GIL released.
pub fn block<F>(py: Python<'_>, fut: F) -> F::Output
where
    F: Future + Send,
    F::Output: Send,
{
    py.allow_threads(|| runtime().block_on(fut))
}

/// Convert a Python object into JSON via the stdlib `json` module.
pub fn py_to_value(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    if obj.is_none() {
        return Ok(Value::Null);
    }
    let json = py.import_bound("json")?;
    let text: String = json.call_method1("dumps", (obj,))?.extract()?;
    serde_json::from_str(&text).map_err(|e| PyValueError::new_err(format!("value: {e}")))
}

/// Convert JSON into a Python object via the stdlib `json` module.
pub fn value_to_py(py: Python<'_>, value: &Value) -> PyResult<PyObject> {
    let json = py.import_bound("json")?;
    Ok(json.call_method1("loads", (value.to_string(),))?.unbind())
}

/// Accept either a JSON document (`str`) or a JSON-compatible Python object.
pub fn arg_value(py: Python<'_>, what: &str, obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    if let Ok(text) = obj.downcast::<PyString>() {
        let text = text.to_str()?;
        return serde_json::from_str(text)
            .map_err(|e| PyValueError::new_err(format!("{what}: {e}")));
    }
    py_to_value(py, obj)
}

/// `arg!(py, what, obj)` - deserialize an argument (JSON text or Python
/// object) into the inferred core type. A macro because `serde` is not a
/// direct dependency of this crate.
macro_rules! arg {
    ($py:expr, $what:expr, $obj:expr) => {
        crate::util::arg_value($py, $what, $obj).and_then(|v| {
            serde_json::from_value(v).map_err(|e| {
                pyo3::exceptions::PyValueError::new_err(format!("{}: {}", $what, e))
            })
        })
    };
}

/// `to_py!(py, value)` - serialize a core value into a native Python object.
macro_rules! to_py {
    ($py:expr, $value:expr) => {
        serde_json::to_value($value)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("serialize: {}", e)))
            .and_then(|v| crate::util::value_to_py($py, &v))
    };
}

pub(crate) use {arg, to_py};

/// Parse a tag match strategy (`"all"` / `"any"`, case-insensitive).
pub fn tag_strategy(strategy: &str) -> PyResult<TagMatchStrategy> {
    match strategy.trim().to_ascii_lowercase().as_str() {
        "" | "all" => Ok(TagMatchStrategy::All),
        "any" => Ok(TagMatchStrategy::Any),
        other => Err(PyValueError::new_err(format!(
            "tag strategy must be 'all' or 'any', got {other:?}"
        ))),
    }
}
