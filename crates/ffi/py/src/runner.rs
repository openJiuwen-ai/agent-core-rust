//! Remote-client bindings (`openjiuwen.core.runner.drunner.remote_client`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::Value;

use openjiuwen_core::remote_agent_access::remoteclient::{
    ProtocolEnum, RemoteClient, RemoteClientConfig, RemoteClientFactory,
};

use crate::runtime::runtime;

fn clients() -> &'static Mutex<HashMap<String, Arc<dyn RemoteClient>>> {
    static CLIENTS: OnceLock<Mutex<HashMap<String, Arc<dyn RemoteClient>>>> = OnceLock::new();
    CLIENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn registered_configs() -> &'static Mutex<HashMap<String, Value>> {
    static CONFIGS: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    CONFIGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn protocol_of(protocol: &str) -> PyResult<ProtocolEnum> {
    ProtocolEnum::from_str(protocol)
        .ok_or_else(|| PyValueError::new_err(format!("unknown protocol: {protocol}")))
}

fn build_config(protocol: &str, config_json: &str) -> PyResult<RemoteClientConfig> {
    let mut value: Value = if config_json.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(config_json)
            .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?
    };
    // The protocol is set explicitly from the Python argument; drop the field
    // so a `"a2a"`/`"A2A"` spelling cannot fail serde decoding.
    if let Some(object) = value.as_object_mut() {
        object.remove("protocol");
    }
    let mut config: RemoteClientConfig = serde_json::from_value(value)
        .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?;
    config.protocol = protocol_of(protocol)?;
    Ok(config)
}

/// `register_remote_client(protocol, config_json)` — record a protocol config.
///
/// The Rust factory registers provider *types*; the Python-facing helper
/// registers the config used by `create_remote_client` when the caller does not
/// pass one explicitly.
#[pyfunction]
#[pyo3(signature = (protocol, config_json = ""))]
fn register_remote_client(protocol: &str, config_json: &str) -> PyResult<()> {
    protocol_of(protocol)?;
    let value: Value = if config_json.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(config_json)
            .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?
    };
    registered_configs()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .insert(protocol.to_lowercase(), value);
    Ok(())
}

/// `create_remote_client(protocol, config_json) -> handle`.
#[pyfunction]
#[pyo3(signature = (protocol, config_json = ""))]
fn create_remote_client(protocol: &str, config_json: &str) -> PyResult<String> {
    let stored = registered_configs()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .get(&protocol.to_lowercase())
        .cloned();
    let text = if !config_json.trim().is_empty() {
        config_json.to_string()
    } else {
        stored.map(|value| value.to_string()).unwrap_or_default()
    };
    let config = build_config(protocol, &text)?;
    let client = RemoteClientFactory::create(config)
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    let handle = format!("rc_{}", uuid::Uuid::new_v4());
    clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .insert(handle.clone(), client);
    Ok(handle)
}

/// `remote_client_invoke(handle, inputs_json, timeout=60.0)`.
#[pyfunction]
#[pyo3(signature = (handle, inputs_json, timeout = 60.0))]
fn remote_client_invoke(
    py: Python<'_>,
    handle: &str,
    inputs_json: &str,
    timeout: f64,
) -> PyResult<String> {
    let client = clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .get(handle)
        .cloned()
        .ok_or_else(|| PyValueError::new_err(format!("unknown remote client handle: {handle}")))?;
    let inputs: HashMap<String, Value> = serde_json::from_str(inputs_json)
        .map_err(|e| PyValueError::new_err(format!("inputs_json: {e}")))?;
    let result = py
        .allow_threads(|| runtime().block_on(client.invoke(inputs, timeout)))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    serde_json::to_string(&result)
        .map_err(|e| PyValueError::new_err(format!("serialize result: {e}")))
}

/// `remote_client_start(handle)`.
#[pyfunction]
fn remote_client_start(py: Python<'_>, handle: &str) -> PyResult<()> {
    let client = clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .get(handle)
        .cloned()
        .ok_or_else(|| PyValueError::new_err(format!("unknown remote client handle: {handle}")))?;
    py.allow_threads(|| runtime().block_on(client.start()))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))
}

/// `remote_client_stop(handle)`.
#[pyfunction]
fn remote_client_stop(py: Python<'_>, handle: &str) -> PyResult<()> {
    let client = clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .remove(handle)
        .ok_or_else(|| PyValueError::new_err(format!("unknown remote client handle: {handle}")))?;
    py.allow_threads(|| runtime().block_on(client.stop()))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(register_remote_client, m)?)?;
    m.add_function(wrap_pyfunction!(create_remote_client, m)?)?;
    m.add_function(wrap_pyfunction!(remote_client_invoke, m)?)?;
    m.add_function(wrap_pyfunction!(remote_client_start, m)?)?;
    m.add_function(wrap_pyfunction!(remote_client_stop, m)?)?;
    Ok(())
}
