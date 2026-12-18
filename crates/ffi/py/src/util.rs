//! Shared FFI helpers: Python ⇄ JSON value bridges, error mapping, blocking
//! calls on the shared runtime, and small argument parsers.

use std::future::Future;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{
    PyBool, PyBytes, PyDict, PyFloat, PyFrozenSet, PyInt, PyList, PyModule, PySet, PyString,
    PyTuple, PyType,
};
use serde_json::{Map, Number, Value};

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::common::TagMatchStrategy;

use crate::runtime::runtime;

/// 递归转换的最大深度（防止自引用对象栈溢出）。
const MAX_DEPTH: usize = 64;

/// Map a core [`BaseError`] to the Python `BaseError` exception.
pub fn err(error: BaseError) -> PyErr {
    crate::common::base_error_to_py(&error)
}

/// Run a future on the shared runtime with the GIL released.
///
/// 已在 Tokio worker 线程上（Rust 回调 Python、Python 又回调 FFI）时不能嵌套
/// `block_on`，否则触发 `Cannot start a runtime from within a runtime`：此时先
/// 释放 GIL，再用 `block_in_place` 把当前线程让给运行时。
pub fn block<F>(py: Python<'_>, fut: F) -> F::Output
where
    F: Future + Send,
    F::Output: Send,
{
    py.allow_threads(|| match tokio::runtime::Handle::try_current() {
        Ok(handle) => tokio::task::block_in_place(|| handle.block_on(fut)),
        Err(_) => runtime().block_on(fut),
    })
}

/// Convert a Python object into JSON.
///
/// 递归转换，支持嵌套在 list / dict 里的 dataclass、pydantic（`model_dump`）、
/// `to_dict` 对象与 `Enum`；旧实现直接 `json.dumps(obj)`，遇到这类对象会报
/// `TypeError: not JSON serializable`。
pub fn py_to_value(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    let _ = py;
    py_to_value_depth(obj, 0)
}

fn py_to_value_depth(obj: &Bound<'_, PyAny>, depth: usize) -> PyResult<Value> {
    if depth > MAX_DEPTH {
        return Err(PyValueError::new_err(format!(
            "value: nesting deeper than {MAX_DEPTH} levels"
        )));
    }

    if obj.is_none() {
        return Ok(Value::Null);
    }
    // bool 必须先于 int 判定（`bool` 是 `int` 的子类）。
    if obj.is_instance_of::<PyBool>() {
        return Ok(Value::Bool(obj.extract::<bool>()?));
    }
    if let Ok(text) = obj.downcast::<PyString>() {
        return Ok(Value::String(text.to_str()?.to_owned()));
    }
    if obj.is_instance_of::<PyInt>() {
        if let Ok(number) = obj.extract::<i64>() {
            return Ok(Value::Number(number.into()));
        }
        if let Ok(number) = obj.extract::<u64>() {
            return Ok(Value::Number(number.into()));
        }
        return Err(PyValueError::new_err(
            "value: integer out of the JSON-safe range",
        ));
    }
    if obj.is_instance_of::<PyFloat>() {
        let number = obj.extract::<f64>()?;
        return Number::from_f64(number)
            .map(Value::Number)
            .ok_or_else(|| PyValueError::new_err("value: non-finite float is not JSON"));
    }
    if let Ok(bytes) = obj.downcast::<PyBytes>() {
        let text = std::str::from_utf8(bytes.as_bytes())
            .map_err(|_| PyValueError::new_err("value: bytes are not valid UTF-8"))?;
        return Ok(Value::String(text.to_owned()));
    }
    if let Ok(dict) = obj.downcast::<PyDict>() {
        let mut map = Map::new();
        for (key, value) in dict.iter() {
            let key = match key.downcast::<PyString>() {
                Ok(text) => text.to_str()?.to_owned(),
                Err(_) => key.str()?.to_str()?.to_owned(),
            };
            map.insert(key, py_to_value_depth(&value, depth + 1)?);
        }
        return Ok(Value::Object(map));
    }
    if obj.is_instance_of::<PyList>() || obj.is_instance_of::<PyTuple>() {
        let mut items = Vec::new();
        for item in obj.iter()? {
            items.push(py_to_value_depth(&item?, depth + 1)?);
        }
        return Ok(Value::Array(items));
    }
    if obj.is_instance_of::<PySet>() || obj.is_instance_of::<PyFrozenSet>() {
        let mut items = Vec::new();
        for item in obj.iter()? {
            items.push(py_to_value_depth(&item?, depth + 1)?);
        }
        return Ok(Value::Array(items));
    }

    let py = obj.py();
    // 类对象本身不可转换：必须先拦截，否则下面的方法探测会调到未绑定方法
    // （报 `TypeError: missing 'self'` 而不是清晰的 ValueError）。
    if obj.is_instance_of::<PyType>() {
        return Err(PyValueError::new_err(format!(
            "value: cannot convert {} to JSON",
            obj.get_type().qualname()?
        )));
    }
    // `unittest.mock.Mock` / `MagicMock` / `AsyncMock` 的 `__getattr__` 会动态伪造
    // `to_wire` / `to_dict` 并递归返回新 Mock，必须在方法探测前拦截（仅当 unittest.mock 已加载）。
    if let Ok(sys) = py.import_bound("sys") {
        if let Ok(modules) = sys.getattr("modules") {
            if let Ok(mock_mod) = modules.get_item("unittest.mock") {
                if let Ok(base_mock) = mock_mod.getattr("NonCallableMock") {
                    if obj.is_instance(&base_mock).unwrap_or(false) {
                        return Err(PyValueError::new_err(format!(
                            "value: cannot convert {} to JSON",
                            obj.get_type().qualname()?
                        )));
                    }
                }
            }
        }
    }
    // Enum → 其 `value`。
    let enum_cls = py.import_bound("enum")?.getattr("Enum")?;
    if obj.is_instance(&enum_cls)? {
        return py_to_value_depth(&obj.getattr("value")?, depth + 1);
    }
    // 跨 FFI 类型优先给 core wire 形状（`to_wire`），其次才是 Python 形状。
    for method in ["to_wire", "model_dump", "to_dict", "dict"] {
        if let Ok(callable) = obj.getattr(method) {
            if callable.is_callable() {
                let converted = callable.call0()?;
                if converted.is(obj) {
                    return Err(PyValueError::new_err(format!(
                        "value: {method}() returned self for {}",
                        obj.get_type().qualname()?
                    )));
                }
                return py_to_value_depth(&converted, depth + 1);
            }
        }
    }
    // dataclass 实例（不是 dataclass 类型本身；用 `PyType` 判定，避免误拒实现
    // `__call__` 的 dataclass 实例）。逐字段读取而不是 `dataclasses.asdict`：
    // 后者内部 `copy.deepcopy`，字段里带不可拷贝句柄会直接报错。
    let dataclasses = py.import_bound("dataclasses")?;
    if dataclasses
        .call_method1("is_dataclass", (obj,))?
        .is_truthy()?
        && !obj.is_instance_of::<PyType>()
    {
        let fields = dataclasses.call_method1("fields", (obj,))?;
        let mut map = Map::new();
        for field in fields.iter()? {
            let field = field?;
            let name = field.getattr("name")?.extract::<String>()?;
            let value = obj.getattr(name.as_str())?;
            map.insert(name, py_to_value_depth(&value, depth + 1)?);
        }
        return Ok(Value::Object(map));
    }
    // 可调用对象（函数 / 类 / 方法）与模块不能静默降级为 `vars(obj)`。
    if obj.is_callable() || obj.is_instance_of::<PyModule>() {
        return Err(PyValueError::new_err(format!(
            "value: cannot convert {} to JSON",
            obj.get_type().qualname()?
        )));
    }
    // 普通对象 → `vars(obj)`。
    if let Ok(vars) = obj.getattr("__dict__") {
        if let Ok(dict) = vars.downcast::<PyDict>() {
            return py_to_value_depth(dict, depth + 1);
        }
    }

    Err(PyValueError::new_err(format!(
        "value: cannot convert {} to JSON",
        obj.get_type().qualname()?
    )))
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
            serde_json::from_value(v)
                .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("{}: {}", $what, e)))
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

/// 把 `input_params`（core `ToolCard` 字段）补成 `parameters`（core `ToolInfo` 字段）。
///
/// 同一个工具卡片在两条 wire 上字段名不同：`ToolCard` 用 `input_params`，`ToolInfo`
/// 用 `parameters`。Python 侧传 `ToolCard` / 旧版 `PyToolCard` / `model_dump()` 结果给
/// `Vec<ToolInfo>` 参数时，schema 会因字段名不匹配被 serde 静默丢掉（模型看到
/// `parameters: {}`）——所有 `Vec<ToolInfo>` 入口都必须先过这里。
pub fn normalize_tool_info(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if !map.contains_key("parameters") {
                if let Some(params) = map.get("input_params").cloned() {
                    map.insert("parameters".to_string(), params);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize_tool_info(item);
            }
        }
        _ => {}
    }
}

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
