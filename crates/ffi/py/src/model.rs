//! Model helpers: provider normalization and settings JSON.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use pyo3::exceptions::{PyIOError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use openjiuwen_core::models::{
    BaseMessage, Model, ModelClientConfig, ModelRequestConfig, OpenAIModelClient,
};

use crate::runtime::runtime;
use crate::util::arg;

const OPENAI_ACCOUNT_PROVIDER: &str = "OpenAIAccount";

fn normalize(provider: &str) -> String {
    let value = provider.trim();
    if value
        .to_lowercase()
        .replace(['-', '_'], "")
        .eq_ignore_ascii_case("openaiaccount")
    {
        OPENAI_ACCOUNT_PROVIDER.to_string()
    } else {
        value.to_string()
    }
}

#[pyfunction]
fn normalize_provider(provider: &str) -> String {
    normalize(provider)
}

#[pyfunction]
fn is_openai_account_provider(provider: &str) -> bool {
    normalize(provider) == OPENAI_ACCOUNT_PROVIDER
}

fn settings_path(path: Option<&str>) -> PathBuf {
    match path {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            let home = std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home).join(".openjiuwen").join("settings.json")
        }
    }
}

#[pyfunction]
#[pyo3(signature = (path=None, strict=false))]
fn load_settings_json(path: Option<&str>, strict: bool) -> PyResult<String> {
    let path = settings_path(path);
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value) => Ok(value.to_string()),
            Err(e) if strict => Err(PyValueError::new_err(format!(
                "invalid settings JSON at {}: {e}",
                path.display()
            ))),
            Err(_) => Ok("{}".to_string()),
        },
        Err(e) if strict => Err(PyIOError::new_err(format!(
            "cannot read settings at {}: {e}",
            path.display()
        ))),
        Err(_) => Ok("{}".to_string()),
    }
}

#[pyfunction]
#[pyo3(signature = (settings_json, path=None))]
fn save_settings_json(settings_json: &str, path: Option<&str>) -> PyResult<()> {
    let value: serde_json::Value = serde_json::from_str(settings_json)
        .map_err(|e| PyValueError::new_err(format!("settings_json: {e}")))?;
    let path = settings_path(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PyIOError::new_err(format!("create {}: {e}", parent.display())))?;
    }
    let text = serde_json::to_string_pretty(&value)
        .map_err(|e| PyValueError::new_err(format!("serialize settings: {e}")))?;
    fs::write(&path, text)
        .map_err(|e| PyIOError::new_err(format!("write {}: {e}", path.display())))?;
    Ok(())
}

/// Python-facing model handle (wraps `openjiuwen_core::models::Model`).
#[pyclass(name = "Model")]
pub struct PyModel {
    inner: Arc<Model>,
}

#[pymethods]
impl PyModel {
    #[staticmethod]
    #[pyo3(signature = (client_config_json, model_config_json=None))]
    fn from_config(client_config_json: &str, model_config_json: Option<&str>) -> PyResult<Self> {
        let client_config: ModelClientConfig = serde_json::from_str(client_config_json)
            .map_err(|e| PyValueError::new_err(format!("client_config_json: {e}")))?;
        let model_config: Option<ModelRequestConfig> = match model_config_json {
            Some(text) if !text.trim().is_empty() => Some(
                serde_json::from_str(text)
                    .map_err(|e| PyValueError::new_err(format!("model_config_json: {e}")))?,
            ),
            _ => None,
        };
        let model = Model::new(client_config, model_config)
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        Ok(Self {
            inner: Arc::new(model),
        })
    }

    /// `model.invoke(model_name, messages_json) -> assistant_message_json`.
    #[pyo3(signature = (model, messages_json))]
    fn invoke(&self, py: Python<'_>, model: &str, messages_json: &str) -> PyResult<String> {
        let messages: Vec<BaseMessage> = serde_json::from_str(messages_json)
            .map_err(|e| PyValueError::new_err(format!("messages_json: {e}")))?;
        let inner = self.inner.clone();
        let message = py
            .allow_threads(|| runtime().block_on(inner.invoke(model, &messages, None)))
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        serde_json::to_string(&message)
            .map_err(|e| PyValueError::new_err(format!("serialize message: {e}")))
    }
}

impl PyModel {
    /// Wrap an already-built core model (used by the resource registry).
    pub(crate) fn from_arc(inner: Arc<Model>) -> Self {
        Self { inner }
    }

    pub(crate) fn inner_arc(&self) -> Arc<Model> {
        self.inner.clone()
    }
}

/// Build a core model from a config document:
/// `{"client_config": {...}, "model_config": {...}}` (both optional shapes
/// accepted, `model_config` may be omitted).
pub(crate) fn model_from_value(py: Python<'_>, value: &serde_json::Value) -> PyResult<Arc<Model>> {
    let _ = py;
    let client = value
        .get("client_config")
        .or_else(|| value.get("clientConfig"))
        .ok_or_else(|| PyValueError::new_err("model: missing 'client_config'"))?;
    let client_config: ModelClientConfig = serde_json::from_value(client.clone())
        .map_err(|e| PyValueError::new_err(format!("client_config: {e}")))?;
    let model_config: Option<ModelRequestConfig> = value
        .get("model_config")
        .or_else(|| value.get("modelConfig"))
        .filter(|v| !v.is_null())
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|e| PyValueError::new_err(format!("model_config: {e}")))
        })
        .transpose()?;
    let model = Model::new(client_config, model_config)
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    Ok(Arc::new(model))
}

/// `OpenAIModelClient` — the OpenAI-compatible model client
/// (`openjiuwen_core::models::OpenAIModelClient`), built from the request
/// config and the client config exactly as the Python class is.
#[pyclass(name = "OpenAIModelClient")]
pub struct PyOpenAIModelClient {
    inner: Arc<OpenAIModelClient>,
}

#[pymethods]
impl PyOpenAIModelClient {
    #[new]
    fn new(
        py: Python<'_>,
        model_config: &Bound<'_, PyAny>,
        model_client_config: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let model_config: ModelRequestConfig = arg!(py, "model_config", model_config)?;
        let client_config: ModelClientConfig = arg!(py, "model_client_config", model_client_config)?;
        let client = OpenAIModelClient::new(model_config, client_config)
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        Ok(Self {
            inner: Arc::new(client),
        })
    }

    /// `BaseModelClient.get_client_name()`.
    #[getter]
    fn client_name(&self) -> &'static str {
        self.inner.get_client_name()
    }

    fn __repr__(&self) -> String {
        format!("OpenAIModelClient({:?})", self.inner.get_client_name())
    }
}

#[pyfunction]
#[pyo3(signature = (client_config_json, model_config_json=None))]
fn init_model(client_config_json: &str, model_config_json: Option<&str>) -> PyResult<PyModel> {
    PyModel::from_config(client_config_json, model_config_json)
}

#[pyfunction]
#[pyo3(signature = (client_config_json, model_config_json=None))]
fn create_model_client(
    client_config_json: &str,
    model_config_json: Option<&str>,
) -> PyResult<PyModel> {
    PyModel::from_config(client_config_json, model_config_json)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyModel>()?;
    m.add_class::<PyOpenAIModelClient>()?;
    m.add_function(wrap_pyfunction!(init_model, m)?)?;
    m.add_function(wrap_pyfunction!(create_model_client, m)?)?;
    m.add_function(wrap_pyfunction!(normalize_provider, m)?)?;
    m.add_function(wrap_pyfunction!(is_openai_account_provider, m)?)?;
    m.add_function(wrap_pyfunction!(load_settings_json, m)?)?;
    m.add_function(wrap_pyfunction!(save_settings_json, m)?)?;
    Ok(())
}
