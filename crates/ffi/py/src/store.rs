//! Store helpers: query-expression AST, checkpoint access, and the
//! foundation adapter layer.
//!
//! The Python query DSL returns `QueryExpr` objects. At the FFI boundary we
//! carry the same information as a JSON AST; Python wrappers in
//! `openjiuwen_py` re-hydrate it into operator-overloaded objects.
//!
//! The second half of this module is the Python ⇄ core bridge for the storage
//! abstractions (`BaseKVStore`, `BaseVectorStore`, `BaseMemoryIndex`,
//! `BaseDbStore`, `StorageCodec`, `SimpleMemoryIndex`); its design note sits at
//! the top of that section.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyList, PyString, PyTuple};
use serde_json::{json, Value};

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::store::kv::{
    BaseKVStore, KvOp, KvPipelineExecutor, KvStorePipeline, RedisValue, StoreError,
};
use openjiuwen_core::store::{
    BaseDbStore, BaseMemoryIndex, BaseVectorStore, CollectionSchema, DbRow, DbStatement, DbValue,
    Embedding, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest, SimpleMemoryIndex,
    StorageCodec, VectorSearchRequest, VectorSearchResult,
};

use crate::util::{arg, block, err, to_py, value_to_py};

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
    m.add_class::<PyBaseKVStore>()?;
    m.add_class::<PyBaseVectorStore>()?;
    m.add_class::<PyBaseMemoryIndex>()?;
    m.add_class::<PyBaseDbStore>()?;
    m.add_class::<PyStorageCodec>()?;
    m.add_class::<PySimpleMemoryIndex>()?;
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

// ============================================================================
// Foundation adapters — Python implementations behind the core store traits
// ============================================================================
//
// `BaseKVStore` / `BaseMemoryIndex` / `BaseVectorStore` / `BaseDbStore` /
// `StorageCodec` are abstract interfaces upstream (`openjiuwen.core.foundation
// .store`): a host subclasses one and hands the instance to the engine. The
// FFI keeps that shape in both directions:
//
// - `PyKVStoreBridge` & co. implement the *core* trait by holding a
//   `PyObject` and calling its methods, so a Python implementation can be
//   injected wherever the core asks for `Arc<dyn BaseKVStore>` (…);
// - the `#[pyclass]` of the same name wraps a Python implementation object and
//   forwards the ABC's methods to it, so it can be passed around as an
//   `openjiuwen_py` object.
//
// Upstream's methods are `async def`; the bridge calls them and drives the
// returned coroutine on a private event loop (`run_awaitable`). The exposed
// pyclass methods are synchronous, like every other binding in this crate: the
// coroutine is run to completion before the call returns.
//
// Known gaps (reported with the batch, not silently papered over):
// - `BaseMemoryIndex::set_embedding_model(&self, Arc<dyn Embedding>)` puts an
//   `Arc` in hand, and an `Arc<dyn Embedding>` has no faithful Python face
//   (its methods are async); the bridge retains the model but does not forward
//   it to the Python implementation.
// - `BaseDbStore::get_async_engine` has no Rust counterpart (the core face is
//   `execute` / `query` / `transaction`), so it is not bound.
// - Documents and schemas cross as JSON-compatible Python objects (dicts /
//   lists), the convention of this crate; pydantic models are accepted on the
//   way back (`model_dump(mode="json")`).

/// Run a Python awaitable to completion.
///
/// `asyncio` refuses to nest `run_until_complete` on a thread that already has
/// a running loop, so in that case the coroutine is driven on a helper thread
/// with its own loop (the caller's GIL is released while waiting). Called from
/// a runtime worker — the core path — the plain branch applies.
fn run_awaitable(py: Python<'_>, awaitable: PyObject) -> PyResult<PyObject> {
    let asyncio = py.import_bound("asyncio")?;
    if asyncio.call_method0("get_running_loop").is_err() {
        let loop_ = asyncio.call_method0("new_event_loop")?;
        let result = loop_.call_method1("run_until_complete", (awaitable,));
        let _ = loop_.call_method0("close");
        return result.map(|value| value.unbind());
    }
    let handle = std::thread::spawn(move || {
        Python::with_gil(|py| -> PyResult<PyObject> {
            let asyncio = py.import_bound("asyncio")?;
            let loop_ = asyncio.call_method0("new_event_loop")?;
            let result = loop_.call_method1("run_until_complete", (awaitable,));
            let _ = loop_.call_method0("close");
            result.map(|value| value.unbind())
        })
    });
    match py.allow_threads(move || handle.join()) {
        Ok(result) => result,
        Err(_) => Err(PyRuntimeError::new_err("adapter thread panicked")),
    }
}

/// Call `obj.name(*args)`, running the result when it is a coroutine.
fn call_python(
    py: Python<'_>,
    obj: &PyObject,
    name: &str,
    args: Vec<PyObject>,
) -> PyResult<PyObject> {
    let items: Vec<Bound<'_, PyAny>> = args.into_iter().map(|item| item.into_bound(py)).collect();
    let args = PyTuple::new_bound(py, items);
    let result = obj.bind(py).call_method1(name, args)?;
    if result.hasattr("__await__")? {
        run_awaitable(py, result.unbind())
    } else {
        Ok(result.unbind())
    }
}

fn adapter_error(op: &str, error: PyErr) -> BaseError {
    build_error(
        StatusCode::MemoryConnectStoreExecutionError,
        format!("python store adapter: {op}: {error}"),
    )
}

fn store_error(op: &'static str, error: PyErr) -> StoreError {
    StoreError::operation(op, error.to_string())
}

fn py_list(py: Python<'_>, items: Vec<PyObject>) -> PyObject {
    let items: Vec<Bound<'_, PyAny>> = items.into_iter().map(|item| item.into_bound(py)).collect();
    PyList::new_bound(py, items).unbind().into()
}

// ---- RedisValue <-> Python ----

fn redis_to_py(py: Python<'_>, value: &RedisValue) -> PyResult<PyObject> {
    Ok(match value {
        RedisValue::String(text) => text.as_str().into_py(py),
        RedisValue::Bytes(bytes) => PyBytes::new_bound(py, bytes).unbind().into(),
        RedisValue::Int(number) | RedisValue::Long(number) => number.into_py(py),
        RedisValue::Bool(flag) => flag.into_py(py),
        RedisValue::Null => py.None(),
        RedisValue::List(items) => {
            let mut converted = Vec::with_capacity(items.len());
            for item in items {
                converted.push(redis_to_py(py, item)?);
            }
            py_list(py, converted)
        }
        RedisValue::Map(map) => {
            let dict = PyDict::new_bound(py);
            for (key, item) in map {
                dict.set_item(key, redis_to_py(py, item)?.into_bound(py))?;
            }
            dict.unbind().into()
        }
    })
}

fn py_to_redis(obj: &Bound<'_, PyAny>) -> PyResult<RedisValue> {
    if obj.is_none() {
        return Ok(RedisValue::Null);
    }
    if let Ok(flag) = obj.downcast::<PyBool>() {
        return Ok(RedisValue::Bool(flag.is_true()));
    }
    if let Ok(text) = obj.downcast::<PyString>() {
        return Ok(RedisValue::String(text.to_str()?.to_string()));
    }
    if let Ok(bytes) = obj.downcast::<PyBytes>() {
        return Ok(RedisValue::Bytes(bytes.as_bytes().to_vec()));
    }
    if let Ok(number) = obj.extract::<i64>() {
        return Ok(RedisValue::Int(number));
    }
    if let Ok(items) = obj.downcast::<PyList>() {
        let mut converted = Vec::with_capacity(items.len());
        for item in items.iter() {
            converted.push(py_to_redis(&item)?);
        }
        return Ok(RedisValue::List(converted));
    }
    if let Ok(dict) = obj.downcast::<PyDict>() {
        let mut converted = BTreeMap::new();
        for (key, item) in dict.iter() {
            converted.insert(key.extract::<String>()?, py_to_redis(&item)?);
        }
        return Ok(RedisValue::Map(converted));
    }
    Err(PyTypeError::new_err(format!(
        "kv value must be str, bytes, int, bool, list, dict or None, got {}",
        obj.get_type().name()?
    )))
}

// ---- JSON-facing helpers (documents, schemas, rows) ----

/// A Python value as JSON, unwrapping a pydantic model through
/// `model_dump(mode="json")` (the `MemoryDoc` / `VectorSearchResult` shape).
fn json_value_of(obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    if obj.is_none() {
        return Ok(Value::Null);
    }
    if obj.hasattr("model_dump")? {
        let kwargs = PyDict::new_bound(obj.py());
        kwargs.set_item("mode", "json")?;
        let empty = PyTuple::empty_bound(obj.py());
        let dumped = obj.call_method("model_dump", &empty, Some(&kwargs))?;
        return crate::util::py_to_value(obj.py(), &dumped);
    }
    crate::util::py_to_value(obj.py(), obj)
}

fn memory_doc_of(obj: &Bound<'_, PyAny>) -> PyResult<MemoryDoc> {
    let value = json_value_of(obj)?;
    serde_json::from_value(value).map_err(|e| PyValueError::new_err(format!("memory doc: {e}")))
}

fn vector_result_of(obj: &Bound<'_, PyAny>) -> PyResult<VectorSearchResult> {
    let value = json_value_of(obj)?;
    serde_json::from_value(value)
        .map_err(|e| PyValueError::new_err(format!("vector search result: {e}")))
}

fn db_value_to_py(py: Python<'_>, value: &DbValue) -> PyResult<PyObject> {
    Ok(match value {
        DbValue::Null => py.None(),
        DbValue::Integer(number) => number.into_py(py),
        DbValue::Real(number) => number.into_py(py),
        DbValue::Text(text) => text.as_str().into_py(py),
        DbValue::Blob(bytes) => PyBytes::new_bound(py, bytes).unbind().into(),
    })
}

fn py_to_db_value(obj: &Bound<'_, PyAny>) -> PyResult<DbValue> {
    if obj.is_none() {
        return Ok(DbValue::Null);
    }
    if let Ok(bytes) = obj.downcast::<PyBytes>() {
        return Ok(DbValue::Blob(bytes.as_bytes().to_vec()));
    }
    if let Ok(text) = obj.downcast::<PyString>() {
        return Ok(DbValue::Text(text.to_str()?.to_string()));
    }
    if let Ok(number) = obj.extract::<i64>() {
        return Ok(DbValue::Integer(number));
    }
    if let Ok(number) = obj.extract::<f64>() {
        return Ok(DbValue::Real(number));
    }
    Err(PyTypeError::new_err(
        "sql value must be None, int, float, str or bytes",
    ))
}

fn db_row_of(obj: &Bound<'_, PyAny>) -> PyResult<DbRow> {
    let dict = obj
        .downcast::<PyDict>()
        .map_err(|_| PyTypeError::new_err("query must return a list of dict rows"))?;
    let mut row = BTreeMap::new();
    for (key, value) in dict.iter() {
        row.insert(key.extract::<String>()?, py_to_db_value(&value)?);
    }
    Ok(DbRow(row))
}

fn db_params_to_py(py: Python<'_>, params: &[DbValue]) -> PyResult<PyObject> {
    let mut items = Vec::with_capacity(params.len());
    for param in params {
        items.push(db_value_to_py(py, param)?);
    }
    Ok(py_list(py, items))
}

// ---- BaseKVStore ----

struct PyKVStoreBridge {
    obj: PyObject,
}

impl PyKVStoreBridge {
    fn new(obj: PyObject) -> Self {
        Self { obj }
    }

    fn call(&self, py: Python<'_>, name: &str, args: Vec<PyObject>) -> PyResult<PyObject> {
        call_python(py, &self.obj, name, args)
    }
}

impl BaseKVStore for PyKVStoreBridge {
    fn set(&self, key: &str, value: &RedisValue) -> Result<(), StoreError> {
        Python::with_gil(|py| {
            let args = vec![key.into_py(py), redis_to_py(py, value)?];
            self.call(py, "set", args).map(|_| ())
        })
        .map_err(|e| store_error("set", e))
    }

    fn exclusive_set(
        &self,
        key: &str,
        value: &RedisValue,
        expiry_secs: Option<u64>,
    ) -> Result<bool, StoreError> {
        Python::with_gil(|py| {
            let args = vec![
                key.into_py(py),
                redis_to_py(py, value)?,
                expiry_secs.into_py(py),
            ];
            let out = self.call(py, "exclusive_set", args)?;
            out.bind(py).is_truthy()
        })
        .map_err(|e| store_error("exclusive_set", e))
    }

    fn get(&self, key: &str) -> Result<RedisValue, StoreError> {
        Python::with_gil(|py| {
            let out = self.call(py, "get", vec![key.into_py(py)])?;
            py_to_redis(out.bind(py))
        })
        .map_err(|e| store_error("get", e))
    }

    fn is_exists(&self, key: &str) -> Result<bool, StoreError> {
        Python::with_gil(|py| {
            let out = self.call(py, "exists", vec![key.into_py(py)])?;
            out.bind(py).is_truthy()
        })
        .map_err(|e| store_error("exists", e))
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        Python::with_gil(|py| self.call(py, "delete", vec![key.into_py(py)]).map(|_| ()))
            .map_err(|e| store_error("delete", e))
    }

    fn get_by_prefix(&self, prefix: &str) -> Result<BTreeMap<String, RedisValue>, StoreError> {
        Python::with_gil(|py| {
            let out = self.call(py, "get_by_prefix", vec![prefix.into_py(py)])?;
            let dict = out
                .bind(py)
                .downcast::<PyDict>()
                .map_err(|_| PyTypeError::new_err("get_by_prefix must return a dict"))?;
            let mut pairs = BTreeMap::new();
            for (key, value) in dict.iter() {
                pairs.insert(key.extract::<String>()?, py_to_redis(&value)?);
            }
            Ok(pairs)
        })
        .map_err(|e: PyErr| store_error("get_by_prefix", e))
    }

    fn delete_by_prefix(&self, prefix: &str, batch_size: Option<u32>) -> Result<(), StoreError> {
        Python::with_gil(|py| {
            let args = vec![prefix.into_py(py), batch_size.into_py(py)];
            self.call(py, "delete_by_prefix", args).map(|_| ())
        })
        .map_err(|e| store_error("delete_by_prefix", e))
    }

    fn mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError> {
        Python::with_gil(|py| {
            let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
            let out = self.call(py, "mget", vec![keys.into_py(py)])?;
            let mut values = Vec::new();
            for item in out.bind(py).iter()? {
                values.push(py_to_redis(&item?)?);
            }
            Ok(values)
        })
        .map_err(|e: PyErr| store_error("mget", e))
    }

    fn batch_delete(&self, keys: &[&str], batch_size: Option<u32>) -> Result<i32, StoreError> {
        Python::with_gil(|py| {
            let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
            let args = vec![keys.into_py(py), batch_size.into_py(py)];
            let out = self.call(py, "batch_delete", args)?;
            Ok(out.bind(py).extract::<i64>()? as i32)
        })
        .map_err(|e: PyErr| store_error("batch_delete", e))
    }

    fn pipeline(&self) -> Result<KvStorePipeline, StoreError> {
        let obj = Python::with_gil(|py| self.obj.clone_ref(py));
        Ok(KvStorePipeline::new(Box::new(PyPipelineExecutor { obj })))
    }
}

/// The pipeline executor behind [`PyKVStoreBridge::pipeline`]: one Python call
/// per queued op. The pipeline channel carries no error, so a failed op leaves
/// `Null` in its result slot.
struct PyPipelineExecutor {
    obj: PyObject,
}

impl KvPipelineExecutor for PyPipelineExecutor {
    fn execute(&self, ops: &[KvOp]) -> Vec<RedisValue> {
        Python::with_gil(|py| {
            let results: Vec<PyResult<RedisValue>> = ops
                .iter()
                .map(|op| {
                    match op {
                        KvOp::Set {
                            key,
                            value,
                            expiry_secs,
                        } => {
                            let args = vec![
                                key.as_str().into_py(py),
                                redis_to_py(py, value)?,
                                (*expiry_secs).into_py(py),
                            ];
                            call_python(py, &self.obj, "set", args).map(|_| RedisValue::Null)
                        }
                        KvOp::Get { key } => {
                            let out = call_python(py, &self.obj, "get", vec![key.as_str().into_py(py)])?;
                            py_to_redis(out.bind(py))
                        }
                        KvOp::Exists { key } => {
                            let out =
                                call_python(py, &self.obj, "exists", vec![key.as_str().into_py(py)])?;
                            out.bind(py).is_truthy().map(RedisValue::Bool)
                        }
                    }
                })
                .collect();
            results
                .into_iter()
                .map(|result| result.unwrap_or(RedisValue::Null))
                .collect()
        })
    }
}

/// `BaseKVStore` — an abstract KV store backed by a Python implementation.
#[pyclass(name = "BaseKVStore")]
pub struct PyBaseKVStore {
    inner: Arc<PyKVStoreBridge>,
}

#[pymethods]
impl PyBaseKVStore {
    #[new]
    fn new(implementation: PyObject) -> Self {
        Self {
            inner: Arc::new(PyKVStoreBridge::new(implementation)),
        }
    }

    fn set(&self, py: Python<'_>, key: &str, value: PyObject) -> PyResult<()> {
        self.inner.call(py, "set", vec![key.into_py(py), value]).map(|_| ())
    }

    #[pyo3(signature = (key, value, expiry=None))]
    fn exclusive_set(
        &self,
        py: Python<'_>,
        key: &str,
        value: PyObject,
        expiry: Option<u64>,
    ) -> PyResult<bool> {
        let args = vec![key.into_py(py), value, expiry.into_py(py)];
        let out = self.inner.call(py, "exclusive_set", args)?;
        out.bind(py).is_truthy()
    }

    fn get(&self, py: Python<'_>, key: &str) -> PyResult<PyObject> {
        self.inner.call(py, "get", vec![key.into_py(py)])
    }

    fn delete(&self, py: Python<'_>, key: &str) -> PyResult<()> {
        self.inner.call(py, "delete", vec![key.into_py(py)]).map(|_| ())
    }

    fn get_by_prefix(&self, py: Python<'_>, prefix: &str) -> PyResult<PyObject> {
        self.inner.call(py, "get_by_prefix", vec![prefix.into_py(py)])
    }

    #[pyo3(signature = (prefix, batch_size=None))]
    fn delete_by_prefix(
        &self,
        py: Python<'_>,
        prefix: &str,
        batch_size: Option<u32>,
    ) -> PyResult<()> {
        let args = vec![prefix.into_py(py), batch_size.into_py(py)];
        self.inner.call(py, "delete_by_prefix", args).map(|_| ())
    }

    fn mget(&self, py: Python<'_>, keys: Vec<String>) -> PyResult<PyObject> {
        self.inner.call(py, "mget", vec![keys.into_py(py)])
    }

    fn __repr__(&self) -> String {
        "BaseKVStore(<python implementation>)".to_string()
    }
}

fn kv_store_of(obj: &Bound<'_, PyAny>) -> Arc<dyn BaseKVStore> {
    match obj.extract::<PyRef<'_, PyBaseKVStore>>() {
        Ok(wrapper) => wrapper.inner.clone(),
        Err(_) => Arc::new(PyKVStoreBridge::new(obj.clone().unbind())),
    }
}

// ---- StorageCodec ----

struct PyStorageCodecBridge {
    obj: PyObject,
}

impl PyStorageCodecBridge {
    fn call(&self, py: Python<'_>, name: &'static str, text: &str) -> PyResult<String> {
        let out = call_python(py, &self.obj, name, vec![text.into_py(py)])?;
        out.bind(py).extract::<String>()
    }
}

impl StorageCodec for PyStorageCodecBridge {
    fn encode(&self, text: &str) -> Result<String, BaseError> {
        Python::with_gil(|py| self.call(py, "encode", text))
            .map_err(|e| adapter_error("encode", e))
    }

    fn decode(&self, data: &str) -> Result<String, BaseError> {
        Python::with_gil(|py| self.call(py, "decode", data))
            .map_err(|e| adapter_error("decode", e))
    }
}

/// `StorageCodec` — the encode/decode protocol, over a Python implementation.
#[pyclass(name = "StorageCodec")]
pub struct PyStorageCodec {
    inner: Arc<dyn StorageCodec>,
}

impl PyStorageCodec {
    fn from_arc(inner: Arc<dyn StorageCodec>) -> Self {
        Self { inner }
    }
}

#[pymethods]
impl PyStorageCodec {
    #[new]
    fn new(implementation: PyObject) -> Self {
        Self {
            inner: Arc::new(PyStorageCodecBridge { obj: implementation }),
        }
    }

    fn encode(&self, text: &str) -> PyResult<String> {
        self.inner.encode(text).map_err(err)
    }

    fn decode(&self, data: &str) -> PyResult<String> {
        self.inner.decode(data).map_err(err)
    }

    fn __repr__(&self) -> String {
        "StorageCodec(<python implementation>)".to_string()
    }
}

fn codec_of(obj: &Bound<'_, PyAny>) -> Arc<dyn StorageCodec> {
    match obj.extract::<PyRef<'_, PyStorageCodec>>() {
        Ok(wrapper) => wrapper.inner.clone(),
        Err(_) => Arc::new(PyStorageCodecBridge {
            obj: obj.clone().unbind(),
        }),
    }
}

// ---- BaseVectorStore ----

struct PyVectorStoreBridge {
    obj: PyObject,
}

impl PyVectorStoreBridge {
    fn new(obj: PyObject) -> Self {
        Self { obj }
    }

    fn call(&self, py: Python<'_>, name: &str, args: Vec<PyObject>) -> PyResult<PyObject> {
        call_python(py, &self.obj, name, args)
    }
}

impl BaseVectorStore for PyVectorStoreBridge {
    fn create_collection<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        collection_name: &'life1 str,
        schema: &'life2 CollectionSchema,
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let schema = to_py!(py, schema)?;
                self.call(
                    py,
                    "create_collection",
                    vec![collection_name.into_py(py), schema],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("create_collection", e))
        })
    }

    fn delete_collection<'life0, 'life1, 'async_trait>(
        &'life0 self,
        collection_name: &'life1 str,
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                self.call(
                    py,
                    "delete_collection",
                    vec![collection_name.into_py(py)],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("delete_collection", e))
        })
    }

    fn collection_exists<'life0, 'life1, 'async_trait>(
        &'life0 self,
        collection_name: &'life1 str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let out = self.call(
                    py,
                    "collection_exists",
                    vec![collection_name.into_py(py)],
                )?;
                out.bind(py).is_truthy()
            })
            .map_err(|e| adapter_error("collection_exists", e))
        })
    }

    fn add_docs<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        collection_name: &'life1 str,
        docs: &'life2 [Value],
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let docs = to_py!(py, docs)?;
                self.call(py, "add_docs", vec![collection_name.into_py(py), docs])
                    .map(|_| ())
            })
            .map_err(|e| adapter_error("add_docs", e))
        })
    }

    fn search<'life0, 'life1, 'async_trait>(
        &'life0 self,
        request: VectorSearchRequest<'life1>,
    ) -> Pin<
        Box<dyn Future<Output = Result<Vec<VectorSearchResult>, BaseError>> + Send + 'async_trait>,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<Vec<VectorSearchResult>> {
                let filters = match request.filters {
                    Some(map) => to_py!(py, map)?,
                    None => py.None(),
                };
                let query: Vec<f64> = request.query_vector.to_vec();
                let out = self.call(
                    py,
                    "search",
                    vec![
                        request.collection_name.into_py(py),
                        query.into_py(py),
                        request.vector_field.into_py(py),
                        request.top_k.into_py(py),
                        filters,
                    ],
                )?;
                let mut results = Vec::new();
                for item in out.bind(py).iter()? {
                    results.push(vector_result_of(&item?)?);
                }
                Ok(results)
            })
            .map_err(|e| adapter_error("search", e))
        })
    }

    fn delete_docs_by_ids<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        ids: &'life1 [String],
        collection_name: &'life2 str,
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let ids: Vec<String> = ids.to_vec();
                self.call(
                    py,
                    "delete_docs_by_ids",
                    vec![collection_name.into_py(py), ids.into_py(py)],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("delete_docs_by_ids", e))
        })
    }

    fn update_collection_metadata<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        collection_name: &'life1 str,
        metadata: &'life2 BTreeMap<String, Value>,
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let metadata = to_py!(py, metadata)?;
                self.call(
                    py,
                    "update_collection_metadata",
                    vec![collection_name.into_py(py), metadata],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("update_collection_metadata", e))
        })
    }
}

/// `BaseVectorStore` — an abstract vector store backed by a Python
/// implementation.
#[pyclass(name = "BaseVectorStore")]
pub struct PyBaseVectorStore {
    inner: Arc<PyVectorStoreBridge>,
}

#[pymethods]
impl PyBaseVectorStore {
    #[new]
    fn new(implementation: PyObject) -> Self {
        Self {
            inner: Arc::new(PyVectorStoreBridge::new(implementation)),
        }
    }

    fn create_collection(
        &self,
        py: Python<'_>,
        collection_name: &str,
        schema: PyObject,
    ) -> PyResult<()> {
        self.inner
            .call(py, "create_collection", vec![collection_name.into_py(py), schema])
            .map(|_| ())
    }

    fn delete_collection(&self, py: Python<'_>, collection_name: &str) -> PyResult<()> {
        self.inner
            .call(py, "delete_collection", vec![collection_name.into_py(py)])
            .map(|_| ())
    }

    fn collection_exists(&self, py: Python<'_>, collection_name: &str) -> PyResult<bool> {
        let out = self
            .inner
            .call(py, "collection_exists", vec![collection_name.into_py(py)])?;
        out.bind(py).is_truthy()
    }

    fn add_docs(&self, py: Python<'_>, collection_name: &str, docs: PyObject) -> PyResult<()> {
        self.inner
            .call(py, "add_docs", vec![collection_name.into_py(py), docs])
            .map(|_| ())
    }

    #[pyo3(signature = (collection_name, query_vector, vector_field, top_k=5, filters=None))]
    fn search(
        &self,
        py: Python<'_>,
        collection_name: &str,
        query_vector: Vec<f64>,
        vector_field: &str,
        top_k: i64,
        filters: Option<PyObject>,
    ) -> PyResult<PyObject> {
        let filters = filters.unwrap_or_else(|| py.None());
        self.inner.call(
            py,
            "search",
            vec![
                collection_name.into_py(py),
                query_vector.into_py(py),
                vector_field.into_py(py),
                top_k.into_py(py),
                filters,
            ],
        )
    }

    fn delete_docs_by_ids(
        &self,
        py: Python<'_>,
        collection_name: &str,
        ids: Vec<String>,
    ) -> PyResult<()> {
        self.inner
            .call(
                py,
                "delete_docs_by_ids",
                vec![collection_name.into_py(py), ids.into_py(py)],
            )
            .map(|_| ())
    }

    fn update_collection_metadata(
        &self,
        py: Python<'_>,
        collection_name: &str,
        metadata: PyObject,
    ) -> PyResult<()> {
        self.inner
            .call(
                py,
                "update_collection_metadata",
                vec![collection_name.into_py(py), metadata],
            )
            .map(|_| ())
    }

    fn __repr__(&self) -> String {
        "BaseVectorStore(<python implementation>)".to_string()
    }
}

fn vector_store_of(obj: &Bound<'_, PyAny>) -> Arc<dyn BaseVectorStore> {
    match obj.extract::<PyRef<'_, PyBaseVectorStore>>() {
        Ok(wrapper) => wrapper.inner.clone(),
        Err(_) => Arc::new(PyVectorStoreBridge::new(obj.clone().unbind())),
    }
}

// ---- BaseMemoryIndex ----

struct PyMemoryIndexBridge {
    obj: PyObject,
    /// The model handed over by the core. Retained so the injection is not
    /// lost; see the module note on why it is not forwarded to Python.
    embedding: std::sync::Mutex<Option<Arc<dyn Embedding>>>,
}

impl PyMemoryIndexBridge {
    fn new(obj: PyObject) -> Self {
        Self {
            obj,
            embedding: std::sync::Mutex::new(None),
        }
    }

    fn call(&self, py: Python<'_>, name: &str, args: Vec<PyObject>) -> PyResult<PyObject> {
        call_python(py, &self.obj, name, args)
    }
}

impl BaseMemoryIndex for PyMemoryIndexBridge {
    fn set_storage_codec(&self, codec: Arc<dyn StorageCodec>) {
        let _ = Python::with_gil(|py| {
            let handle = Py::new(py, PyStorageCodec::from_arc(codec))?;
            self.call(py, "set_storage_codec", vec![handle.into_any()])
        });
    }

    fn set_embedding_model(&self, model: Arc<dyn Embedding>) {
        if let Ok(mut slot) = self.embedding.lock() {
            *slot = Some(model);
        }
    }

    fn add_memories<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        user_id: &'life1 str,
        scope_id: &'life2 str,
        memories: &'life3 [MemoryDoc],
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let memories = to_py!(py, memories)?;
                self.call(
                    py,
                    "add_memories",
                    vec![user_id.into_py(py), scope_id.into_py(py), memories],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("add_memories", e))
        })
    }

    fn update_memories<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        user_id: &'life1 str,
        scope_id: &'life2 str,
        memories: &'life3 [MemoryDoc],
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let memories = to_py!(py, memories)?;
                self.call(
                    py,
                    "update_memories",
                    vec![user_id.into_py(py), scope_id.into_py(py), memories],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("update_memories", e))
        })
    }

    fn delete_memories<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        user_id: &'life1 str,
        scope_id: &'life2 str,
        ids: &'life3 [String],
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let ids: Vec<String> = ids.to_vec();
                self.call(
                    py,
                    "delete_memories",
                    vec![user_id.into_py(py), scope_id.into_py(py), ids.into_py(py)],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("delete_memories", e))
        })
    }

    fn delete_by_user_and_scope<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        user_id: &'life1 str,
        scope_id: &'life2 str,
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                self.call(
                    py,
                    "delete_by_user_and_scope",
                    vec![user_id.into_py(py), scope_id.into_py(py)],
                )
                .map(|_| ())
            })
            .map_err(|e| adapter_error("delete_by_user_and_scope", e))
        })
    }

    fn search<'life0, 'life1, 'async_trait>(
        &'life0 self,
        request: MemoryIndexSearchRequest<'life1>,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Vec<(MemoryDoc, f64)>, BaseError>> + Send + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<Vec<(MemoryDoc, f64)>> {
                let mem_types = match request.mem_types {
                    Some(types) => types.to_vec().into_py(py),
                    None => py.None(),
                };
                let out = self.call(
                    py,
                    "search",
                    vec![
                        request.user_id.into_py(py),
                        request.scope_id.into_py(py),
                        request.query.into_py(py),
                        mem_types,
                        request.top_k.into_py(py),
                    ],
                )?;
                let mut results = Vec::new();
                for entry in out.bind(py).iter()? {
                    let entry = entry?;
                    let doc = memory_doc_of(&entry.get_item(0)?)?;
                    let score = entry.get_item(1)?.extract::<f64>()?;
                    results.push((doc, score));
                }
                Ok(results)
            })
            .map_err(|e| adapter_error("search", e))
        })
    }

    fn get_by_id<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        user_id: &'life1 str,
        scope_id: &'life2 str,
        mem_id: &'life3 str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<MemoryDoc>, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<Option<MemoryDoc>> {
                let out = self.call(
                    py,
                    "get_by_id",
                    vec![
                        user_id.into_py(py),
                        scope_id.into_py(py),
                        mem_id.into_py(py),
                    ],
                )?;
                let out = out.bind(py);
                if out.is_none() {
                    return Ok(None);
                }
                Ok(Some(memory_doc_of(out)?))
            })
            .map_err(|e| adapter_error("get_by_id", e))
        })
    }

    fn list_memories<'life0, 'life1, 'async_trait>(
        &'life0 self,
        request: MemoryIndexListRequest<'life1>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<MemoryDoc>, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<Vec<MemoryDoc>> {
                let mem_types = match request.mem_types {
                    Some(types) => types.to_vec().into_py(py),
                    None => py.None(),
                };
                let out = self.call(
                    py,
                    "list_memories",
                    vec![
                        request.user_id.into_py(py),
                        request.scope_id.into_py(py),
                        request.offset.into_py(py),
                        request.limit.into_py(py),
                        mem_types,
                    ],
                )?;
                let mut docs = Vec::new();
                for item in out.bind(py).iter()? {
                    docs.push(memory_doc_of(&item?)?);
                }
                Ok(docs)
            })
            .map_err(|e| adapter_error("list_memories", e))
        })
    }

    fn list_user_scopes<'life0, 'async_trait>(
        &'life0 self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<(String, String)>, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<Vec<(String, String)>> {
                let out = self.call(py, "list_user_scopes", Vec::new())?;
                let mut scopes = Vec::new();
                for entry in out.bind(py).iter()? {
                    let entry = entry?;
                    scopes.push((
                        entry.get_item(0)?.extract::<String>()?,
                        entry.get_item(1)?.extract::<String>()?,
                    ));
                }
                Ok(scopes)
            })
            .map_err(|e| adapter_error("list_user_scopes", e))
        })
    }
}

/// `BaseMemoryIndex` — an abstract memory index backed by a Python
/// implementation.
#[pyclass(name = "BaseMemoryIndex")]
pub struct PyBaseMemoryIndex {
    inner: Arc<PyMemoryIndexBridge>,
}

#[pymethods]
impl PyBaseMemoryIndex {
    #[new]
    fn new(implementation: PyObject) -> Self {
        Self {
            inner: Arc::new(PyMemoryIndexBridge::new(implementation)),
        }
    }

    fn set_storage_codec(&self, py: Python<'_>, codec: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner
            .call(py, "set_storage_codec", vec![codec.clone().unbind()])
            .map(|_| ())
    }

    fn add_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        memories: PyObject,
    ) -> PyResult<()> {
        self.inner
            .call(
                py,
                "add_memories",
                vec![user_id.into_py(py), scope_id.into_py(py), memories],
            )
            .map(|_| ())
    }

    fn update_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        memories: PyObject,
    ) -> PyResult<()> {
        self.inner
            .call(
                py,
                "update_memories",
                vec![user_id.into_py(py), scope_id.into_py(py), memories],
            )
            .map(|_| ())
    }

    fn delete_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        ids: Vec<String>,
    ) -> PyResult<()> {
        self.inner
            .call(
                py,
                "delete_memories",
                vec![user_id.into_py(py), scope_id.into_py(py), ids.into_py(py)],
            )
            .map(|_| ())
    }

    fn delete_by_user_and_scope(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
    ) -> PyResult<()> {
        self.inner
            .call(
                py,
                "delete_by_user_and_scope",
                vec![user_id.into_py(py), scope_id.into_py(py)],
            )
            .map(|_| ())
    }

    #[pyo3(signature = (user_id, scope_id, query, mem_types=None, top_k=10))]
    fn search(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        query: &str,
        mem_types: Option<Vec<String>>,
        top_k: i64,
    ) -> PyResult<PyObject> {
        let mem_types = match mem_types {
            Some(types) => types.into_py(py),
            None => py.None(),
        };
        self.inner.call(
            py,
            "search",
            vec![
                user_id.into_py(py),
                scope_id.into_py(py),
                query.into_py(py),
                mem_types,
                top_k.into_py(py),
            ],
        )
    }

    fn get_by_id(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> PyResult<PyObject> {
        self.inner.call(
            py,
            "get_by_id",
            vec![
                user_id.into_py(py),
                scope_id.into_py(py),
                mem_id.into_py(py),
            ],
        )
    }

    #[pyo3(signature = (user_id, scope_id, offset=0, limit=100, mem_types=None))]
    fn list_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        offset: i64,
        limit: i64,
        mem_types: Option<Vec<String>>,
    ) -> PyResult<PyObject> {
        let mem_types = match mem_types {
            Some(types) => types.into_py(py),
            None => py.None(),
        };
        self.inner.call(
            py,
            "list_memories",
            vec![
                user_id.into_py(py),
                scope_id.into_py(py),
                offset.into_py(py),
                limit.into_py(py),
                mem_types,
            ],
        )
    }

    fn list_user_scopes(&self, py: Python<'_>) -> PyResult<PyObject> {
        self.inner.call(py, "list_user_scopes", Vec::new())
    }

    fn __repr__(&self) -> String {
        "BaseMemoryIndex(<python implementation>)".to_string()
    }
}

#[allow(dead_code)]
fn memory_index_of(obj: &Bound<'_, PyAny>) -> Arc<dyn BaseMemoryIndex> {
    match obj.extract::<PyRef<'_, PyBaseMemoryIndex>>() {
        Ok(wrapper) => wrapper.inner.clone(),
        Err(_) => Arc::new(PyMemoryIndexBridge::new(obj.clone().unbind())),
    }
}

// ---- BaseDbStore ----

struct PyDbStoreBridge {
    obj: PyObject,
}

impl PyDbStoreBridge {
    fn new(obj: PyObject) -> Self {
        Self { obj }
    }

    fn call(&self, py: Python<'_>, name: &str, args: Vec<PyObject>) -> PyResult<PyObject> {
        call_python(py, &self.obj, name, args)
    }
}

impl BaseDbStore for PyDbStoreBridge {
    fn execute<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        sql: &'life1 str,
        params: &'life2 [DbValue],
    ) -> Pin<Box<dyn Future<Output = Result<usize, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let params = db_params_to_py(py, params)?;
                let out = self.call(py, "execute", vec![sql.into_py(py), params])?;
                out.bind(py).extract::<usize>()
            })
            .map_err(|e| adapter_error("execute", e))
        })
    }

    fn query<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        sql: &'life1 str,
        params: &'life2 [DbValue],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<DbRow>, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<Vec<DbRow>> {
                let params = db_params_to_py(py, params)?;
                let out = self.call(py, "query", vec![sql.into_py(py), params])?;
                let mut rows = Vec::new();
                for item in out.bind(py).iter()? {
                    rows.push(db_row_of(&item?)?);
                }
                Ok(rows)
            })
            .map_err(|e| adapter_error("query", e))
        })
    }

    fn transaction<'life0, 'life1, 'async_trait>(
        &'life0 self,
        statements: &'life1 [DbStatement],
    ) -> Pin<Box<dyn Future<Output = Result<usize, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| -> PyResult<usize> {
                let mut batch = Vec::with_capacity(statements.len());
                for statement in statements {
                    let params = db_params_to_py(py, &statement.params)?;
                    let entry = PyDict::new_bound(py);
                    entry.set_item("sql", statement.sql.as_str())?;
                    entry.set_item("params", params.into_bound(py))?;
                    batch.push(entry.unbind().into());
                }
                let out = self.call(py, "transaction", vec![py_list(py, batch)])?;
                out.bind(py).extract::<usize>()
            })
            .map_err(|e| adapter_error("transaction", e))
        })
    }
}

/// `BaseDbStore` — the SQL handle behind the core trait.
///
/// Upstream's whole surface is `get_async_engine() -> AsyncEngine`, which has
/// no Rust counterpart; the bound methods are the core face (`execute` /
/// `query` / `transaction`).
#[pyclass(name = "BaseDbStore")]
pub struct PyBaseDbStore {
    inner: Arc<PyDbStoreBridge>,
}

#[pymethods]
impl PyBaseDbStore {
    #[new]
    fn new(implementation: PyObject) -> Self {
        Self {
            inner: Arc::new(PyDbStoreBridge::new(implementation)),
        }
    }

    fn execute(&self, py: Python<'_>, sql: &str, params: PyObject) -> PyResult<usize> {
        let out = self.inner.call(py, "execute", vec![sql.into_py(py), params])?;
        out.bind(py).extract::<usize>()
    }

    fn query(&self, py: Python<'_>, sql: &str, params: PyObject) -> PyResult<PyObject> {
        self.inner.call(py, "query", vec![sql.into_py(py), params])
    }

    fn transaction(&self, py: Python<'_>, statements: PyObject) -> PyResult<usize> {
        let out = self.inner.call(py, "transaction", vec![statements])?;
        out.bind(py).extract::<usize>()
    }

    fn __repr__(&self) -> String {
        "BaseDbStore(<python implementation>)".to_string()
    }
}

#[allow(dead_code)]
fn db_store_of(obj: &Bound<'_, PyAny>) -> Arc<dyn BaseDbStore> {
    match obj.extract::<PyRef<'_, PyBaseDbStore>>() {
        Ok(wrapper) => wrapper.inner.clone(),
        Err(_) => Arc::new(PyDbStoreBridge::new(obj.clone().unbind())),
    }
}

// ---- Embedding (Python model behind the core trait) ----

struct PyEmbeddingBridge {
    obj: PyObject,
}

impl Embedding for PyEmbeddingBridge {
    fn embed_query<'life0, 'life1, 'async_trait>(
        &'life0 self,
        text: &'life1 str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<f64>, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let out = call_python(py, &self.obj, "embed_query", vec![text.into_py(py)])?;
                out.bind(py).extract::<Vec<f64>>()
            })
            .map_err(|e| adapter_error("embed_query", e))
        })
    }

    fn embed_documents<'life0, 'life1, 'async_trait>(
        &'life0 self,
        texts: &'life1 [String],
        batch_size: Option<i64>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Vec<f64>>, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Python::with_gil(|py| {
                let texts: Vec<String> = texts.to_vec();
                let out = call_python(
                    py,
                    &self.obj,
                    "embed_documents",
                    vec![texts.into_py(py), batch_size.into_py(py)],
                )?;
                out.bind(py).extract::<Vec<Vec<f64>>>()
            })
            .map_err(|e| adapter_error("embed_documents", e))
        })
    }

    /// `dimension` is a property upstream; a callable is also accepted.
    fn dimension(&self) -> i64 {
        Python::with_gil(|py| -> PyResult<i64> {
            let value = self.obj.bind(py).getattr("dimension")?;
            if value.is_callable() {
                value.call0()?.extract::<i64>()
            } else {
                value.extract::<i64>()
            }
        })
        .unwrap_or(0)
    }
}

fn embedding_of(obj: &Bound<'_, PyAny>) -> Arc<dyn Embedding> {
    Arc::new(PyEmbeddingBridge {
        obj: obj.clone().unbind(),
    })
}

// ---- SimpleMemoryIndex ----

/// `SimpleMemoryIndex` — the concrete index over a KV store and a vector
/// store (both may be Python implementations), with an optional embedding
/// model.
#[pyclass(name = "SimpleMemoryIndex")]
pub struct PySimpleMemoryIndex {
    inner: Arc<SimpleMemoryIndex>,
}

#[pymethods]
impl PySimpleMemoryIndex {
    #[new]
    #[pyo3(signature = (kv_store, vector_store, embedding_model=None))]
    fn new(
        kv_store: &Bound<'_, PyAny>,
        vector_store: &Bound<'_, PyAny>,
        embedding_model: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let index = Arc::new(SimpleMemoryIndex::new(
            kv_store_of(kv_store),
            vector_store_of(vector_store),
        ));
        if let Some(model) = embedding_model.filter(|value| !value.is_none()) {
            index.set_embedding_model(embedding_of(model));
        }
        Ok(Self { inner: index })
    }

    fn set_embedding_model(&self, model: &Bound<'_, PyAny>) {
        self.inner.set_embedding_model(embedding_of(model));
    }

    fn set_storage_codec(&self, codec: &Bound<'_, PyAny>) {
        self.inner.set_storage_codec(codec_of(codec));
    }

    fn add_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        memories: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let memories: Vec<MemoryDoc> = arg!(py, "memories", memories)?;
        let index = self.inner.clone();
        let (user_id, scope_id) = (user_id.to_string(), scope_id.to_string());
        block(py, async move {
            index.add_memories(&user_id, &scope_id, &memories).await
        })
        .map_err(err)
    }

    fn update_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        memories: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let memories: Vec<MemoryDoc> = arg!(py, "memories", memories)?;
        let index = self.inner.clone();
        let (user_id, scope_id) = (user_id.to_string(), scope_id.to_string());
        block(py, async move {
            index.update_memories(&user_id, &scope_id, &memories).await
        })
        .map_err(err)
    }

    fn delete_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        ids: Vec<String>,
    ) -> PyResult<()> {
        let index = self.inner.clone();
        let (user_id, scope_id) = (user_id.to_string(), scope_id.to_string());
        block(py, async move {
            index.delete_memories(&user_id, &scope_id, &ids).await
        })
        .map_err(err)
    }

    fn delete_by_user_and_scope(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
    ) -> PyResult<()> {
        let index = self.inner.clone();
        let (user_id, scope_id) = (user_id.to_string(), scope_id.to_string());
        block(py, async move {
            index.delete_by_user_and_scope(&user_id, &scope_id).await
        })
        .map_err(err)
    }

    #[pyo3(signature = (user_id, scope_id, query, mem_types=None, top_k=10))]
    fn search(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        query: &str,
        mem_types: Option<Vec<String>>,
        top_k: i64,
    ) -> PyResult<PyObject> {
        let request = MemoryIndexSearchRequest {
            user_id,
            scope_id,
            query,
            mem_types: mem_types.as_deref(),
            top_k,
        };
        let index = self.inner.clone();
        let results = block(py, async move { index.search(request).await }).map_err(err)?;
        let pairs: Vec<Value> = results
            .iter()
            .map(|(doc, score)| {
                serde_json::json!([serde_json::to_value(doc).unwrap_or(Value::Null), score])
            })
            .collect();
        value_to_py(py, &Value::Array(pairs))
    }

    fn get_by_id(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> PyResult<PyObject> {
        let (user_id, scope_id, mem_id) = (
            user_id.to_string(),
            scope_id.to_string(),
            mem_id.to_string(),
        );
        let index = self.inner.clone();
        let doc = block(py, async move {
            index.get_by_id(&user_id, &scope_id, &mem_id).await
        })
        .map_err(err)?;
        match doc {
            Some(doc) => to_py!(py, &doc),
            None => Ok(py.None()),
        }
    }

    #[pyo3(signature = (user_id, scope_id, offset=0, limit=100, mem_types=None))]
    fn list_memories(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        offset: i64,
        limit: i64,
        mem_types: Option<Vec<String>>,
    ) -> PyResult<PyObject> {
        let request = MemoryIndexListRequest {
            user_id,
            scope_id,
            offset,
            limit,
            mem_types: mem_types.as_deref(),
        };
        let index = self.inner.clone();
        let docs = block(py, async move { index.list_memories(request).await }).map_err(err)?;
        to_py!(py, &docs)
    }

    fn list_user_scopes(&self, py: Python<'_>) -> PyResult<PyObject> {
        let index = self.inner.clone();
        let scopes = block(py, async move { index.list_user_scopes().await }).map_err(err)?;
        to_py!(py, &scopes)
    }

    fn __repr__(&self) -> String {
        "SimpleMemoryIndex(<kv store>, <vector store>)".to_string()
    }
}
