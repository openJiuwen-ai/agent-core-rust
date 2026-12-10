//! Workflow bindings: `Workflow`, its components, conditions and branch
//! routing.

use std::collections::HashMap;
use std::sync::Arc;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::Value;

use openjiuwen_core::graph::EdgeSource;
use openjiuwen_core::session::create_workflow_session;
use openjiuwen_core::workflow::ExpandSubgraph;
use openjiuwen_core::workflow::{
    BranchComponent, BranchCondition, BranchRouter, BranchTarget, ComponentComposable, End,
    ExpressionCondition, FuncCondition, IntentDetectionCompConfig, IntentDetectionComponent,
LLMCompConfig, LLMComponent,
    NumberCondition, QuestionerComponent, QuestionerConfig, ToolComponent, ToolComponentConfig,
    Workflow, WorkflowCard,
};

use crate::util::{arg, arg_value, block, err, to_py, value_to_py};

// ---------------------------------------------------------------- component handle

/// A workflow component (`ComponentComposable`) handed to `Workflow`.
#[pyclass(name = "WorkflowComponent")]
pub struct PyWorkflowComponent {
    pub(crate) inner: Arc<dyn ComponentComposable>,
}

#[pymethods]
impl PyWorkflowComponent {
    fn __repr__(&self) -> String {
        "WorkflowComponent".to_string()
    }
}

fn component_of(obj: &Bound<'_, PyAny>) -> PyResult<Arc<dyn ComponentComposable>> {
    if let Ok(component) = obj.extract::<PyRef<PyWorkflowComponent>>() {
        return Ok(component.inner.clone());
    }
    Err(PyValueError::new_err(
        "component must be a workflow component (End / BranchComponent / LLMComponent / ...)",
    ))
}

// ---------------------------------------------------------------- workflow

/// `Workflow` - the workflow facade.
#[pyclass(name = "Workflow")]
pub struct PyWorkflow {
    pub(crate) inner: Arc<tokio::sync::Mutex<Workflow>>,
}

#[pymethods]
impl PyWorkflow {
    #[new]
    #[pyo3(signature = (card=None))]
    fn new(py: Python<'_>, card: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let card: WorkflowCard = match card {
            Some(obj) if !obj.is_none() => match obj.extract::<PyRef<PyWorkflowCard>>() {
                Ok(wrapped) => wrapped.inner.clone(),
                Err(_) => arg!(py, "card", obj)?,
            },
            _ => WorkflowCard::default(),
        };
        Ok(Self {
            inner: Arc::new(tokio::sync::Mutex::new(Workflow::new(card))),
        })
    }

    #[getter]
    fn card(&self, py: Python<'_>) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let card = block(py, async move { inner.lock().await.card().clone() });
        to_py!(py, &card)
    }

    #[getter]
    fn end_comp_id(&self, py: Python<'_>) -> String {
        let inner = self.inner.clone();
        block(py, async move { inner.lock().await.end_comp_id().to_string() })
    }

    #[pyo3(signature = (start_comp_id, component, inputs_schema=None, outputs_schema=None, name=None))]
    fn set_start_comp(
        &self,
        py: Python<'_>,
        start_comp_id: &str,
        component: &Bound<'_, PyAny>,
        inputs_schema: Option<&Bound<'_, PyAny>>,
        outputs_schema: Option<&Bound<'_, PyAny>>,
        name: Option<&str>,
    ) -> PyResult<()> {
        let component = component_of(component)?;
        let inputs = opt_value(py, inputs_schema)?;
        let outputs = opt_value(py, outputs_schema)?;
        let start_comp_id = start_comp_id.to_string();
        let name = name.map(str::to_string);
        let inner = self.inner.clone();
        block(py, async move {
            let mut workflow = inner.lock().await;
            workflow
                .set_start_comp(&start_comp_id, component.as_ref(), inputs, outputs, name.as_deref())
                .map(|_| ())
        })
        .map_err(err)
    }

    #[pyo3(signature = (end_comp_id, component, inputs_schema=None, outputs_schema=None, stream_inputs_schema=None, stream_outputs_schema=None, response_mode=None, name=None))]
    #[allow(clippy::too_many_arguments)]
    fn set_end_comp(
        &self,
        py: Python<'_>,
        end_comp_id: &str,
        component: &Bound<'_, PyAny>,
        inputs_schema: Option<&Bound<'_, PyAny>>,
        outputs_schema: Option<&Bound<'_, PyAny>>,
        stream_inputs_schema: Option<&Bound<'_, PyAny>>,
        stream_outputs_schema: Option<&Bound<'_, PyAny>>,
        response_mode: Option<&str>,
        name: Option<&str>,
    ) -> PyResult<()> {
        let component = component_of(component)?;
        let inputs = opt_value(py, inputs_schema)?;
        let outputs = opt_value(py, outputs_schema)?;
        let stream_inputs = opt_value(py, stream_inputs_schema)?;
        let stream_outputs = opt_value(py, stream_outputs_schema)?;
        let end_comp_id = end_comp_id.to_string();
        let response_mode = response_mode.map(str::to_string);
        let name = name.map(str::to_string);
        let inner = self.inner.clone();
        block(py, async move {
            let mut workflow = inner.lock().await;
            workflow
                .set_end_comp(
                    &end_comp_id,
                    component.as_ref(),
                    inputs,
                    outputs,
                    stream_inputs,
                    stream_outputs,
                    response_mode.as_deref(),
                    name.as_deref(),
                )
                .map(|_| ())
        })
        .map_err(err)
    }

    #[pyo3(signature = (comp_id, component, **kwargs))]
    fn add_workflow_comp(
        &self,
        py: Python<'_>,
        comp_id: &str,
        component: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<()> {
        let component = component_of(component)?;
        let mut args = openjiuwen_core::workflow::AddWorkflowCompArgs::default();
        if let Some(kwargs) = kwargs {
            let document = crate::util::py_to_value(py, kwargs.as_any())?;
            if let Some(map) = document.as_object() {
                if let Some(value) = map.get("wait_for_all").and_then(Value::as_bool) {
                    args.wait_for_all = Some(value);
                }
                if let Some(value) = map.get("inputs_schema") {
                    args.inputs_schema = Some(value.clone());
                }
                if let Some(value) = map.get("outputs_schema") {
                    args.outputs_schema = Some(value.clone());
                }
                if let Some(value) = map.get("stream_inputs_schema") {
                    args.stream_inputs_schema = Some(value.clone());
                }
                if let Some(value) = map.get("stream_outputs_schema") {
                    args.stream_outputs_schema = Some(value.clone());
                }
                if let Some(value) = map.get("max_retries").and_then(Value::as_i64) {
                    args.max_retries = value as i32;
                }
                if let Some(value) = map.get("timeout").and_then(Value::as_f64) {
                    args.timeout = value;
                }
                if let Some(value) = map.get("name").and_then(Value::as_str) {
                    args.name = Some(value.to_string());
                }
            }
        }
        let comp_id = comp_id.to_string();
        let inner = self.inner.clone();
        block(py, async move {
            let mut workflow = inner.lock().await;
            workflow
                .add_workflow_comp(&comp_id, component.as_ref(), args)
                .map(|_| ())
        })
        .map_err(err)
    }

    /// `add_connection(src, target)`; `src` is a component id or a list of ids.
    fn add_connection(&self, py: Python<'_>, src_comp_id: &Bound<'_, PyAny>, target_comp_id: &str) -> PyResult<()> {
        let source = edge_source(py, src_comp_id)?;
        let target = target_comp_id.to_string();
        let inner = self.inner.clone();
        block(py, async move {
            let mut workflow = inner.lock().await;
            workflow.add_connection(source, &target).map(|_| ())
        })
        .map_err(err)
    }

    fn add_stream_connection(&self, py: Python<'_>, src_comp_id: &str, target_comp_id: &str) -> PyResult<()> {
        let src = src_comp_id.to_string();
        let target = target_comp_id.to_string();
        let inner = self.inner.clone();
        block(py, async move {
            let mut workflow = inner.lock().await;
            workflow.add_stream_connection(&src, &target).map(|_| ())
        })
        .map_err(err)
    }

    fn add_conditional_connection(
        &self,
        py: Python<'_>,
        src_comp_id: &str,
        router: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let router = match router.extract::<PyRef<PyBranchRouter>>() {
            Ok(router) => router.inner.clone() as openjiuwen_core::graph::Router,
            Err(_) => {
                return Err(PyValueError::new_err(
                    "router must be a BranchRouter",
                ))
            }
        };
        let src = src_comp_id.to_string();
        let inner = self.inner.clone();
        block(py, async move {
            let mut workflow = inner.lock().await;
            workflow.add_conditional_connection(&src, router).map(|_| ())
        })
        .map_err(err)
    }

    #[pyo3(signature = (inputs=None, session_id=None, context=None))]
    fn invoke(
        &self,
        py: Python<'_>,
        inputs: Option<&Bound<'_, PyAny>>,
        session_id: Option<&str>,
        context: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let inputs = match inputs {
            Some(obj) if !obj.is_none() => arg_value(py, "inputs", obj)?,
            _ => serde_json::json!({}),
        };
        let context = opt_value(py, context)?;
        let session_id = session_id.map(str::to_string);
        let inner = self.inner.clone();
        let output = block(py, async move {
            let mut workflow = inner.lock().await;
            let session = create_workflow_session(session_id.as_deref());
            workflow.invoke(inputs, session, context).await
        })
        .map_err(err)?;
        to_py!(py, &output)
    }

    /// `stream(inputs, session_id=None, context=None)` - drains the chunk
    /// stream into a list (Python yields an async generator).
    #[pyo3(signature = (inputs=None, session_id=None, context=None))]
    fn stream(
        &self,
        py: Python<'_>,
        inputs: Option<&Bound<'_, PyAny>>,
        session_id: Option<&str>,
        context: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let inputs = match inputs {
            Some(obj) if !obj.is_none() => arg_value(py, "inputs", obj)?,
            _ => serde_json::json!({}),
        };
        let context = opt_value(py, context)?;
        let session_id = session_id.map(str::to_string);
        let inner = self.inner.clone();
        let chunks = block(py, async move {
            let mut workflow = inner.lock().await;
            let session = create_workflow_session(session_id.as_deref());
            let mut chunks: Vec<Value> = Vec::new();
            let result = workflow
                .stream(inputs, session, context, None, |chunk| {
                    if let Ok(value) = serde_json::to_value(&chunk) {
                        chunks.push(value);
                    }
                })
                .await;
            result.map(|_| chunks)
        })
        .map_err(err)?;
        value_to_py(py, &Value::Array(chunks))
    }

    #[pyo3(signature = (title="", expand_subgraph=false, enable_animation=false))]
    fn draw(&self, py: Python<'_>, title: &str, expand_subgraph: bool, enable_animation: bool) -> PyResult<String> {
        let title = title.to_string();
        let inner = self.inner.clone();
        block(py, async move {
            let workflow = inner.lock().await;
            workflow.draw(
                &title,
                ExpandSubgraph::Bool(expand_subgraph),
                enable_animation,
            )
        })
        .map_err(err)
    }
}

fn opt_value(py: Python<'_>, obj: Option<&Bound<'_, PyAny>>) -> PyResult<Option<Value>> {
    match obj {
        Some(obj) if !obj.is_none() => Ok(Some(arg_value(py, "value", obj)?)),
        _ => Ok(None),
    }
}

fn edge_source(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<EdgeSource> {
    match obj.extract::<String>() {
        Ok(id) => Ok(EdgeSource::Single(id)),
        Err(_) => {
            let _ = py;
            Ok(EdgeSource::Many(obj.extract()?))
        }
    }
}

/// Workflow card metadata.
#[pyclass(name = "WorkflowCard")]
#[derive(Clone)]
pub struct PyWorkflowCard {
    pub(crate) inner: WorkflowCard,
}

#[pymethods]
impl PyWorkflowCard {
    #[new]
    #[pyo3(signature = (value=None, **kwargs))]
    fn new(
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<Self> {
        let mut document = match value {
            Some(obj) if !obj.is_none() => arg_value(py, "card", obj)?,
            _ => serde_json::json!({}),
        };
        if let Some(kwargs) = kwargs {
            let extra = crate::util::py_to_value(py, kwargs.as_any())?;
            if let (Some(map), Some(fields)) = (document.as_object_mut(), extra.as_object()) {
                for (key, value) in fields {
                    map.insert(key.clone(), value.clone());
                }
            }
        }
        Ok(Self {
            inner: serde_json::from_value(document)
                .map_err(|e| PyValueError::new_err(format!("card: {e}")))?,
        })
    }

    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner)
    }

    #[getter]
    fn id(&self) -> String {
        self.inner.id.clone()
    }

    #[getter]
    fn name(&self) -> String {
        self.inner.name.clone()
    }
}

// ---------------------------------------------------------------- conditions & components

macro_rules! component_class {
    ($name:ident, $py_name:literal, $core:ty, $build:expr) => {
        #[pyclass(name = $py_name)]
        pub struct $name {
            pub(crate) inner: Arc<$core>,
        }

        impl $name {
            fn wrap(inner: $core) -> Self {
                Self {
                    inner: Arc::new(inner),
                }
            }
        }

        #[pymethods]
        impl $name {
            #[new]
            #[pyo3(signature = (value=None))]
            fn new(py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
                let build: fn(Python<'_>, Option<&Bound<'_, PyAny>>) -> PyResult<$core> = $build;
                Ok(Self::wrap(build(py, value)?))
            }

            /// Hand this component to `Workflow`.
            fn as_component(&self) -> PyWorkflowComponent {
                PyWorkflowComponent {
                    inner: self.inner.clone() as Arc<dyn ComponentComposable>,
                }
            }
        }
    };
}

component_class!(PyEnd, "End", End, |py, value| {
    let conf = match value {
        Some(obj) if !obj.is_none() => Some(arg_value(py, "conf", obj)?),
        _ => None,
    };
    End::new(conf).map_err(err)
});

/// `BranchComponent` - a branch node with `add_branch`.
#[pyclass(name = "BranchComponent")]
pub struct PyBranchComponent {
    pub(crate) inner: Arc<BranchComponent>,
}

#[pymethods]
impl PyBranchComponent {
    #[new]
    fn new() -> Self {
        Self {
            inner: Arc::new(BranchComponent::new()),
        }
    }

    fn as_component(&self) -> PyWorkflowComponent {
        PyWorkflowComponent {
            inner: self.inner.clone() as Arc<dyn ComponentComposable>,
        }
    }

    #[pyo3(signature = (condition, target, branch_id=None))]
    fn add_branch(
        &self,
        condition: &Bound<'_, PyAny>,
        target: &Bound<'_, PyAny>,
        branch_id: Option<&str>,
    ) -> PyResult<()> {
        let condition = branch_condition(condition)?;
        let target = branch_target(target)?;
        self.inner
            .add_branch(condition, target, branch_id)
            .map_err(err)
    }
}

component_class!(PyLLMComponent, "LLMComponent", LLMComponent, |py, value| {
    let config: LLMCompConfig = match value {
        Some(obj) if !obj.is_none() => arg!(py, "component_config", obj)?,
        _ => return Err(PyValueError::new_err("LLMComponent requires component_config")),
    };
    Ok(LLMComponent::new(config))
});

component_class!(PyToolComponent, "ToolComponent", ToolComponent, |py, value| {
    let config: ToolComponentConfig = match value {
        Some(obj) if !obj.is_none() => arg!(py, "config", obj)?,
        _ => return Err(PyValueError::new_err("ToolComponent requires config")),
    };
    Ok(ToolComponent::new(config))
});

/// `IntentDetectionComponent` - LLM intent routing with `add_branch`.
#[pyclass(name = "IntentDetectionComponent")]
pub struct PyIntentDetectionComponent {
    pub(crate) inner: Arc<IntentDetectionComponent>,
}

#[pymethods]
impl PyIntentDetectionComponent {
    #[new]
    #[pyo3(signature = (component_config=None))]
    fn new(py: Python<'_>, component_config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let config: IntentDetectionCompConfig = match component_config {
            Some(obj) if !obj.is_none() => arg!(py, "component_config", obj)?,
            _ => IntentDetectionCompConfig::default(),
        };
        Ok(Self {
            inner: Arc::new(IntentDetectionComponent::new(config)),
        })
    }

    fn as_component(&self) -> PyWorkflowComponent {
        PyWorkflowComponent {
            inner: self.inner.clone() as Arc<dyn ComponentComposable>,
        }
    }

    #[pyo3(signature = (condition, target, branch_id=None))]
    fn add_branch(
        &self,
        condition: &Bound<'_, PyAny>,
        target: &Bound<'_, PyAny>,
        branch_id: Option<&str>,
    ) -> PyResult<()> {
        let condition = branch_condition(condition)?;
        let target = branch_target(target)?;
        self.inner.add_branch(condition, target, branch_id).map_err(err)
    }
}

component_class!(
    PyQuestionerComponent,
    "QuestionerComponent",
    QuestionerComponent,
    |py, value| {
        let config: QuestionerConfig = match value {
            Some(obj) if !obj.is_none() => arg!(py, "questioner_comp_config", obj)?,
            _ => return Err(PyValueError::new_err("QuestionerComponent requires config")),
        };
        QuestionerComponent::new(config).map_err(err)
    }
);

/// `BranchRouter` - conditional routing with `add_branch`.
#[pyclass(name = "BranchRouter")]
pub struct PyBranchRouter {
    pub(crate) inner: Arc<BranchRouter>,
}

#[pymethods]
impl PyBranchRouter {
    #[new]
    #[pyo3(signature = (report_trace=false))]
    fn new(report_trace: bool) -> Self {
        Self {
            inner: Arc::new(BranchRouter::new(report_trace)),
        }
    }

    /// `add_branch(condition, target, branch_id=None)`; `condition` is a
    /// string expression or a zero-argument callable.
    #[pyo3(signature = (condition, target, branch_id=None))]
    fn add_branch(
        &self,
        condition: &Bound<'_, PyAny>,
        target: &Bound<'_, PyAny>,
        branch_id: Option<&str>,
    ) -> PyResult<()> {
        let condition = branch_condition(condition)?;
        let target = branch_target(target)?;
        self.inner
            .add_branch(condition, target, branch_id)
            .map_err(err)
    }
}


fn branch_condition(condition: &Bound<'_, PyAny>) -> PyResult<BranchCondition> {
    if let Ok(expression) = condition.extract::<String>() {
        return Ok(BranchCondition::Expression(expression));
    }
    if condition.is_callable() {
        let func = condition.clone().unbind();
        return Ok(BranchCondition::Func(Arc::new(move || {
            Python::with_gil(|py| {
                func.bind(py)
                    .call0()
                    .and_then(|value| value.extract::<bool>())
                    .unwrap_or(false)
            })
        })));
    }
    Err(PyValueError::new_err(
        "condition must be a string expression or a zero-argument callable",
    ))
}

fn branch_target(target: &Bound<'_, PyAny>) -> PyResult<BranchTarget> {
    match target.extract::<String>() {
        Ok(id) => Ok(BranchTarget::from(id)),
        Err(_) => Ok(BranchTarget::from(target.extract::<Vec<String>>()?)),
    }
}

// ---- plain conditions (used by Python as standalone objects) ----

/// `ArrayCondition(arrays)`.
#[pyclass(name = "ArrayCondition")]
pub struct PyArrayCondition {
    pub(crate) inner: Arc<openjiuwen_core::workflow::ArrayCondition>,
}

#[pymethods]
impl PyArrayCondition {
    #[new]
    fn new(py: Python<'_>, arrays: &Bound<'_, PyAny>) -> PyResult<Self> {
        let value = arg_value(py, "arrays", arrays)?;
        let map = value
            .as_object()
            .cloned()
            .ok_or_else(|| PyValueError::new_err("arrays must be a dict"))?;
        let condition = openjiuwen_core::workflow::ArrayCondition::new(Value::Object(map));
        Ok(Self {
            inner: Arc::new(condition),
        })
    }
}

/// `ExpressionCondition(expression)`.
#[pyclass(name = "ExpressionCondition")]
pub struct PyExpressionCondition {
    pub(crate) inner: Arc<ExpressionCondition>,
}

#[pymethods]
impl PyExpressionCondition {
    #[new]
    fn new(expression: &str) -> PyResult<Self> {
        Ok(Self {
            inner: Arc::new(ExpressionCondition::new(expression).map_err(err)?),
        })
    }
}

/// `FuncCondition(func)`.
#[pyclass(name = "FuncCondition")]
pub struct PyFuncCondition {
    pub(crate) inner: Arc<FuncCondition>,
}

#[pymethods]
impl PyFuncCondition {
    #[new]
    fn new(func: &Bound<'_, PyAny>) -> PyResult<Self> {
        if !func.is_callable() {
            return Err(PyValueError::new_err("func must be callable"));
        }
        let func = func.clone().unbind();
        let handler: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || {
            Python::with_gil(|py| {
                func.bind(py)
                    .call0()
                    .and_then(|value| value.extract::<bool>())
                    .unwrap_or(false)
            })
        });
        Ok(Self {
            inner: Arc::new(FuncCondition::new(handler)),
        })
    }
}

/// `NumberCondition(limit)`.
#[pyclass(name = "NumberCondition")]
pub struct PyNumberCondition {
    pub(crate) inner: Arc<NumberCondition>,
}

#[pymethods]
impl PyNumberCondition {
    #[new]
    fn new(py: Python<'_>, limit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let value = arg_value(py, "limit", limit)?;
        Ok(Self {
            inner: Arc::new(NumberCondition::new(value)),
        })
    }
}

#[pyfunction]
fn generate_workflow_key(workflow_id: &str, workflow_version: &str) -> String {
    openjiuwen_core::workflow::generate_workflow_key(workflow_id, workflow_version)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(generate_workflow_key, m)?)?;
    m.add_class::<PyWorkflow>()?;
    m.add_class::<PyWorkflowCard>()?;
    m.add_class::<PyWorkflowComponent>()?;
    m.add_class::<PyBranchRouter>()?;
    m.add_class::<PyBranchComponent>()?;
    m.add_class::<PyEnd>()?;
    m.add_class::<PyLLMComponent>()?;
    m.add_class::<PyToolComponent>()?;
    m.add_class::<PyIntentDetectionComponent>()?;
    m.add_class::<PyQuestionerComponent>()?;
    m.add_class::<PyArrayCondition>()?;
    m.add_class::<PyExpressionCondition>()?;
    m.add_class::<PyFuncCondition>()?;
    m.add_class::<PyNumberCondition>()?;
    Ok(())
}
