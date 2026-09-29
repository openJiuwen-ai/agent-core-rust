use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use openjiuwen_core::runner::runner::Runner;
use openjiuwen_core::workflow::{WorkflowConfig, WorkflowSpec};
use serde_json::{json, Map, Value};

use crate::registry;
use crate::runtime::RuntimeInner;

/// C ABI handle for the workflow configuration types currently implemented by
/// openjiuwen-core.  This is deliberately a configuration builder; the actual
/// workflow execution engine is not part of the Rust core yet.
pub struct OpenJiuwenWorkflow {
    config: Mutex<WorkflowConfig>,
}

impl OpenJiuwenWorkflow {
    pub fn from_json(value: Value) -> Result<Self, String> {
        let mut config = WorkflowConfig::new();
        if !value.is_null() {
            let object = value
                .as_object()
                .ok_or_else(|| "workflow config must be a JSON object".to_string())?;
            if let Some(card) = object.get("card") {
                config.set_card(card.clone());
            }
            if let Some(depth) = object.get("workflow_max_nesting_depth") {
                let depth = depth
                    .as_i64()
                    .ok_or_else(|| "workflow_max_nesting_depth must be an integer".to_string())?;
                let depth = i32::try_from(depth)
                    .map_err(|_| "workflow_max_nesting_depth is out of range".to_string())?;
                config.set_workflow_max_nesting_depth(depth);
            }
            if let Some(spec) = object.get("spec") {
                config.set_spec(spec_from_json(spec)?);
            }
        }
        Ok(Self {
            config: Mutex::new(config),
        })
    }

    pub fn add_component(&self, component: Value) -> Result<(), String> {
        let object = component
            .as_object()
            .ok_or_else(|| "component config must be a JSON object".to_string())?;
        let id = ["id", "component_id", "name"]
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_str))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                "component config requires a non-empty id, component_id, or name".to_string()
            })?
            .to_string();
        let mut config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        let mut components = config.spec().comp_configs().clone();
        components.insert(id, component);
        config.spec_mut().set_comp_configs(components);
        Ok(())
    }

    pub fn add_connect(&self, source: String, target: String) -> Result<(), String> {
        self.add_edge(source, json!({"target": target}))
    }

    pub fn add_condition_connect(
        &self,
        source: String,
        target: String,
        condition: String,
    ) -> Result<(), String> {
        self.add_edge(source, json!({"target": target, "condition": condition}))
    }

    fn add_edge(&self, source: String, edge: Value) -> Result<(), String> {
        if source.is_empty() {
            return Err("edge source must not be empty".to_string());
        }
        if edge
            .get("target")
            .and_then(Value::as_str)
            .is_some_and(str::is_empty)
        {
            return Err("edge target must not be empty".to_string());
        }
        let mut config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        let mut edges = config.spec().edges().clone();
        match edges.entry(source) {
            serde_json::map::Entry::Vacant(entry) => {
                entry.insert(Value::Array(vec![edge]));
            }
            serde_json::map::Entry::Occupied(mut entry) => match entry.get_mut() {
                Value::Array(items) => items.push(edge),
                previous => {
                    let old = std::mem::replace(previous, Value::Null);
                    *previous = Value::Array(vec![old, edge]);
                }
            },
        }
        config.spec_mut().set_edges(edges);
        Ok(())
    }

    pub fn to_json(&self) -> Result<Value, String> {
        let config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        Ok(json!({
            "card": config.card().cloned().unwrap_or(Value::Null),
            "spec": spec_to_json(config.spec()),
            "workflow_max_nesting_depth": config.workflow_max_nesting_depth(),
        }))
    }
}

fn object_field(object: &Map<String, Value>, name: &str) -> Result<Map<String, Value>, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(value)) => Ok(value.clone()),
        Some(_) => Err(format!("workflow spec {name} must be a JSON object")),
    }
}

fn spec_from_json(value: &Value) -> Result<WorkflowSpec, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "workflow spec must be a JSON object".to_string())?;
    let mut spec = WorkflowSpec::new();
    spec.set_edges(object_field(object, "edges")?);
    spec.set_stream_edges(object_field(object, "stream_edges")?);
    spec.set_comp_configs(object_field(object, "comp_configs")?);
    if let Some(start_nodes) = object.get("start_nodes") {
        spec.set_start_nodes(
            start_nodes
                .as_array()
                .ok_or_else(|| "workflow spec start_nodes must be an array".to_string())?
                .clone(),
        );
    }
    Ok(spec)
}

fn spec_to_json(spec: &WorkflowSpec) -> Value {
    json!({
        "edges": spec.edges(),
        "stream_edges": spec.stream_edges(),
        "comp_configs": spec.comp_configs(),
        "start_nodes": spec.start_nodes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_components_and_edges() {
        let workflow = OpenJiuwenWorkflow::from_json(json!({
            "card": {"id": "wf"},
            "workflow_max_nesting_depth": 20
        }))
        .unwrap();
        workflow
            .add_component(json!({"id": "source", "type": "input"}))
            .unwrap();
        workflow
            .add_component(json!({"component_id": "sink", "type": "output"}))
            .unwrap();
        workflow
            .add_connect("source".into(), "sink".into())
            .unwrap();
        workflow
            .add_condition_connect("source".into(), "sink".into(), "ok".into())
            .unwrap();

        let value = workflow.to_json().unwrap();
        assert_eq!(value["workflow_max_nesting_depth"], 10);
        assert_eq!(value["spec"]["comp_configs"]["source"]["type"], "input");
        assert_eq!(
            value["spec"]["edges"]["source"].as_array().unwrap().len(),
            2
        );
    }
}

// ---------------------------------------------------------------------------
// Execution engine
//
// `openjiuwen-core` deliberately does not sink a workflow engine: `workflow/`
// holds only `WorkflowConfig`/`WorkflowSpec` POJOs and the module doc says the
// engine "stays Java". `ResourceMgr::add_workflow` is a hard `ConfigError` stub
// for the same reason. So the engine lives here, in the C ABI layer, as a
// pregel-style worklist walk over the `WorkflowSpec` the builder produced.
//
// Node contract (all fields JSON):
//
//   {
//     "id": "n1",                       // or "component_id" / "name" (normalised at add time)
//     "type": "input" | "output" | "component" | "agent" | "workflow" | "passthrough",
//     "ref": "<component/agent/workflow id>",   // optional; defaults to the node id
//     "config": { ... }                 // optional; see `decorate`
//   }
//
// Dispatch by `type`:
//   * `input`        -> node input is the workflow input (bypasses `decorate`).
//   * `output`       -> terminal; its input becomes the run's `output`.
//   * `component`    -> `openjiuwen_resource_register_component` handle,
//                       `ProcessStreamInput(input)`.
//   * `agent`        -> `ResourceMgr` agent, `BaseAgent::invoke(input, None)`.
//   * `workflow`     -> a workflow registered by id, run recursively with
//                       `depth + 1` (bounded by `workflow_max_nesting_depth`).
//   * `passthrough`  -> identity.
//
// Edge contract (produced by the builder's `add_connect` / `add_condition_connect`):
//   `edges[from] = [ {"target": "to"} | {"target": "to", "condition": "ok"} | "to" ]`
//
// A conditional edge fires only when the source node's output selects that
// branch (see `branch_of`); unconditional edges always fire.
// ---------------------------------------------------------------------------

/// Hard cap on node executions per run (mirrors `graph::MAX_RECURSIVE_LIMIT`).
pub const MAX_STEPS: usize = openjiuwen_core::graph::MAX_RECURSIVE_LIMIT as usize;

/// Sentinel prefix marking "the event callback asked to stop".
pub const CANCELLED: &str = "__openjiuwen_cancelled__";

/// What a node does when the engine reaches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeKind {
    Input,
    Output,
    Component,
    Agent,
    Workflow,
    Passthrough,
}

/// A node resolved from `WorkflowSpec::comp_configs`.
#[derive(Debug, Clone)]
struct NodePlan {
    id: String,
    kind: NodeKind,
    reference: String,
    config: Option<Value>,
}

/// Signature of the `run_stream` event sink: JSON event in, `false` = stop.
pub type EventSink<'a> = &'a (dyn Fn(Value) -> bool + Send + Sync);

fn parse_node(id: &str, config: &Value) -> NodePlan {
    let kind = match config
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("component")
        .to_ascii_lowercase()
        .as_str()
    {
        "input" | "start" => NodeKind::Input,
        "output" | "end" => NodeKind::Output,
        "agent" => NodeKind::Agent,
        "workflow" | "sub_workflow" | "subworkflow" => NodeKind::Workflow,
        "passthrough" | "identity" => NodeKind::Passthrough,
        _ => NodeKind::Component,
    };
    let reference = ["ref", "component_id", "agent_id", "workflow_id"]
        .iter()
        .find_map(|key| config.get(*key).and_then(Value::as_str))
        .filter(|value| !value.is_empty())
        .unwrap_or(id)
        .to_string();
    NodePlan {
        id: id.to_string(),
        kind,
        reference,
        config: config
            .get("config")
            .filter(|value| !value.is_null())
            .cloned(),
    }
}

/// Merge a node's static `config` into the value it receives.
fn decorate(payload: Value, config: Option<&Value>) -> Value {
    match config {
        None => payload,
        Some(config) => json!({ "input": payload, "_config": config }),
    }
}

/// Outgoing edges of `node` as `(target, condition)`.
fn successors(edges: &Map<String, Value>, node: &str) -> Vec<(String, Option<String>)> {
    let Some(value) = edges.get(node) else {
        return Vec::new();
    };
    let items: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let mut result = Vec::new();
    for item in items {
        match item {
            Value::String(target) if !target.is_empty() => result.push((target.clone(), None)),
            Value::Object(object) => {
                if let Some(target) = object
                    .get("target")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                {
                    let condition = object
                        .get("condition")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    result.push((target.to_string(), condition));
                }
            }
            _ => {}
        }
    }
    result
}

/// The branch a node's output selects, if any. Reads `_branch` / `branch` on an
/// object, or the scalar itself.
fn branch_of(output: &Value) -> Option<String> {
    match output {
        Value::Object(object) => object
            .get("_branch")
            .or_else(|| object.get("branch"))
            .and_then(|value| match value {
                Value::String(value) => Some(value.clone()),
                Value::Null => None,
                other => Some(other.to_string()),
            }),
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

/// Targets to enqueue after `node` ran with `output`.
fn select(outgoing: &[(String, Option<String>)], output: &Value) -> Vec<String> {
    let branch = branch_of(output);
    outgoing
        .iter()
        .filter(|(_, condition)| match condition {
            None => true,
            Some(condition) => branch.as_deref() == Some(condition.as_str()),
        })
        .map(|(target, _)| target.clone())
        .collect()
}

impl OpenJiuwenWorkflow {
    /// Register `node_id` as an explicit entry point (mirrors `WorkflowSpec.start_nodes`).
    pub fn add_start_node(&self, node_id: String) -> Result<(), String> {
        if node_id.is_empty() {
            return Err("start node id must not be empty".to_string());
        }
        let mut config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        let mut nodes = config.spec().start_nodes().to_vec();
        if !nodes
            .iter()
            .any(|value| value.as_str() == Some(node_id.as_str()))
        {
            nodes.push(Value::String(node_id));
        }
        config.spec_mut().set_start_nodes(nodes);
        Ok(())
    }

    /// The resolved plan: nodes, edges, explicit start nodes.
    fn plan_snapshot(&self) -> Result<(Vec<NodePlan>, Map<String, Value>, Vec<String>), String> {
        let config = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?;
        let nodes = config
            .spec()
            .comp_configs()
            .iter()
            .map(|(id, config)| parse_node(id, config))
            .collect();
        let edges = config.spec().edges().clone();
        let start_nodes = config
            .spec()
            .start_nodes()
            .iter()
            .filter_map(|value| match value {
                Value::String(id) if !id.is_empty() => Some(id.clone()),
                Value::Object(object) => object
                    .get("id")
                    .or_else(|| object.get("node_id"))
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned),
                _ => None,
            })
            .collect();
        Ok((nodes, edges, start_nodes))
    }

    /// Run the workflow to completion on `runtime`'s tokio runtime.
    ///
    /// Returns `{"output": …, "nodes": {node_id: output}, "steps": n,
    /// "terminated": "completed"}`. Sub-workflow nesting is bounded by the
    /// config's `workflow_max_nesting_depth`.
    pub fn run(
        &self,
        runtime: &RuntimeInner,
        input: Value,
        on_event: Option<EventSink<'_>>,
    ) -> Result<Value, String> {
        let max_depth = self
            .config
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())?
            .workflow_max_nesting_depth();
        runtime
            .runtime
            .block_on(run_inner(self, input, 0, max_depth, on_event))
    }
}

/// Emit one event; `Err(CANCELLED)` when the sink asks to stop.
fn emit(on_event: Option<EventSink<'_>>, event: Value) -> Result<(), String> {
    if let Some(sink) = on_event {
        if !sink(event) {
            return Err(format!(
                "{CANCELLED}: workflow run cancelled by event callback"
            ));
        }
    }
    Ok(())
}

fn run_inner<'a>(
    workflow: &'a OpenJiuwenWorkflow,
    input: Value,
    depth: i32,
    max_depth: i32,
    on_event: Option<EventSink<'a>>,
) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>> {
    Box::pin(async move {
        if depth > max_depth {
            return Err(format!(
                "workflow nesting depth {depth} exceeds workflow_max_nesting_depth {max_depth}"
            ));
        }
        let (nodes, edges, start_nodes) = workflow.plan_snapshot()?;

        // Entry points: explicit start nodes, else input-type nodes, else every
        // node with no incoming edge. Deterministic order (sorted).
        let mut worklist: VecDeque<(String, Value)> = VecDeque::new();
        if !start_nodes.is_empty() {
            for id in start_nodes {
                worklist.push_back((id, input.clone()));
            }
        } else {
            let mut targets: HashSet<String> = HashSet::new();
            for source in edges.keys() {
                for (target, _) in successors(&edges, source) {
                    targets.insert(target);
                }
            }
            let mut auto: Vec<String> = nodes
                .iter()
                .filter(|node| node.kind == NodeKind::Input || !targets.contains(node.id.as_str()))
                .map(|node| node.id.clone())
                .collect();
            auto.sort();
            for id in auto {
                worklist.push_back((id, input.clone()));
            }
        }
        if worklist.is_empty() {
            return Err("workflow has no start nodes and no input nodes".to_string());
        }

        let mut outputs: Map<String, Value> = Map::new();
        let mut final_output: Value = Value::Null;
        let mut final_node: Option<String> = None;
        // Execution-order bookkeeping: `serde_json::Map` is key-ordered (BTreeMap),
        // so `outputs.iter().last()` would pick the lexicographically-last node id,
        // not the node that finished last. Track both explicitly instead.
        let mut last_executed: Option<(String, Value)> = None;
        let mut steps = 0usize;

        while let Some((node_id, payload)) = worklist.pop_front() {
            steps += 1;
            if steps > MAX_STEPS {
                return Err(format!(
                    "workflow exceeded {MAX_STEPS} node executions (possible cycle)"
                ));
            }
            let plan = nodes
                .iter()
                .find(|node| node.id == node_id)
                .ok_or_else(|| format!("workflow references unknown node '{node_id}'"))?;

            let node_input = match plan.kind {
                NodeKind::Input => payload,
                _ => decorate(payload, plan.config.as_ref()),
            };
            emit(
                on_event,
                json!({"phase": "node_start", "node": plan.id, "depth": depth, "input": node_input}),
            )?;

            let output = execute_node(plan, node_input, depth, max_depth, on_event).await?;

            emit(
                on_event,
                json!({"phase": "node_end", "node": plan.id, "depth": depth, "output": output}),
            )?;
            if plan.kind == NodeKind::Output {
                final_output = output.clone();
                final_node = Some(plan.id.clone());
            }
            outputs.insert(plan.id.clone(), output.clone());
            last_executed = Some((plan.id.clone(), output.clone()));

            for target in select(&successors(&edges, &plan.id), &output) {
                worklist.push_back((target, output.clone()));
            }
        }

        if final_output.is_null() {
            // No explicit `output` node: the last executed node wins.
            if let Some((id, value)) = last_executed {
                final_output = value;
                final_node = Some(id);
            }
        }

        Ok(json!({
            "output": final_output,
            "output_node": final_node,
            "nodes": outputs,
            "steps": steps,
            "terminated": "completed",
        }))
    })
}

async fn execute_node(
    plan: &NodePlan,
    node_input: Value,
    depth: i32,
    max_depth: i32,
    on_event: Option<EventSink<'_>>,
) -> Result<Value, String> {
    match plan.kind {
        NodeKind::Input | NodeKind::Output | NodeKind::Passthrough => Ok(node_input),
        NodeKind::Component => {
            let component = registry::get_component(&plan.reference)
                .ok_or_else(|| format!("component '{}' is not registered", plan.reference))?;
            // `Component::Run` is the node-execution entry; `process_stream_input`
            // is only the fallback for components migrated onto the streaming-only
            // shape. Preferring `run` keeps the old C++ execution contract intact.
            component.invoke_node(&node_input)
        }
        NodeKind::Agent => {
            let entry = {
                let manager = Runner::resource_mgr();
                let guard = manager.read().await;
                guard.get_agent_by_id(&plan.reference)
            }
            .ok_or_else(|| format!("agent '{}' is not registered", plan.reference))?;
            let mut agent = entry.build();
            agent
                .invoke(node_input, None)
                .await
                .map_err(|error| error.message().to_string())
        }
        NodeKind::Workflow => {
            let sub = registry::get_workflow(&plan.reference)
                .ok_or_else(|| format!("workflow '{}' is not registered", plan.reference))?;
            // Unwrap the nested run's envelope so a sub-workflow is transparent
            // to its parent: the parent receives the child's `output`, not the
            // child's bookkeeping fields.
            let nested = run_inner(&sub, node_input, depth + 1, max_depth, on_event).await?;
            Ok(nested.get("output").cloned().unwrap_or(nested))
        }
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use crate::abi::{
        owned_json, OpenJiuwenComponentCallbacks, OpenJiuwenError, OpenJiuwenJsonView,
        OpenJiuwenOwnedJson, STATUS_OK,
    };
    use crate::component::OpenJiuwenComponent;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn runtime() -> RuntimeInner {
        RuntimeInner::new(None).unwrap()
    }

    fn workflow(config: Value) -> OpenJiuwenWorkflow {
        OpenJiuwenWorkflow::from_json(config).unwrap()
    }

    struct Counter {
        calls: Arc<AtomicUsize>,
    }

    unsafe extern "C" fn tag(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        *output = owned_json(&json!({"tagged": value})).unwrap();
        STATUS_OK
    }

    /// A component that selects a branch from its input's `branch` field.
    unsafe extern "C" fn branch(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        let picked = value
            .get("branch")
            .or_else(|| value.pointer("/input/branch"))
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_string();
        *output = owned_json(&json!({"_branch": picked})).unwrap();
        STATUS_OK
    }

    /// A component with a constant output - used to exercise the cycle guard
    /// without the payload nesting on every iteration.
    unsafe extern "C" fn constant(
        userdata: *mut c_void,
        _input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        *output = owned_json(&json!({"ok": true})).unwrap();
        STATUS_OK
    }

    /// `Run`-shape node: echoes whatever it was handed, under a marker key.
    unsafe extern "C" fn run_marker(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        *output = owned_json(&json!({"ran": value})).unwrap();
        STATUS_OK
    }

    /// Streaming-only component (the pre-`run` shape), exercised through the
    /// fallback path.
    fn component(
        id: &str,
        process: crate::abi::OpenJiuwenComponentProcessFn,
    ) -> (OpenJiuwenComponent, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(Counter {
            calls: calls.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata,
            run: None,
            process_stream_input: Some(process),
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        (
            OpenJiuwenComponent::new(id, id, "component", callbacks).unwrap(),
            calls,
        )
    }

    /// `Run`-only component: the shape every tvservice component has.
    fn run_component(
        id: &str,
        run: crate::abi::OpenJiuwenComponentRunFn,
    ) -> (OpenJiuwenComponent, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(Counter {
            calls: calls.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata,
            run: Some(run),
            process_stream_input: None,
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        (
            OpenJiuwenComponent::new(id, id, "component", callbacks).unwrap(),
            calls,
        )
    }

    #[test]
    fn linear_chain_runs_start_to_output() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "linear"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "mid", "type": "component", "ref": "eng-mid"}))
            .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();
        wf.add_connect("mid".into(), "out".into()).unwrap();

        let (component, calls) = component("eng-mid", tag);
        assert!(registry::register_component(Arc::new(component)).is_none());

        let result = wf.run(&rt, json!({"value": 7}), None).unwrap();
        assert_eq!(result["steps"], 3);
        assert_eq!(result["output_node"], "out");
        assert_eq!(result["output"], json!({"tagged": {"value": 7}}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(result["terminated"], "completed");
        registry::unregister_component("eng-mid");
    }

    /// A `run`-only component (the shape every tvservice component has) is
    /// dispatched through `Run`, and a node `config` still reaches it decorated.
    #[test]
    fn run_only_component_is_dispatched_through_run() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "run-shape"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "mid", "type": "component", "ref": "eng-run"}))
            .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();
        wf.add_connect("mid".into(), "out".into()).unwrap();

        let (comp, calls) = run_component("eng-run", run_marker);
        registry::register_component(Arc::new(comp));

        let result = wf.run(&rt, json!({"value": 11}), None).unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "Run must be the entry point"
        );
        assert_eq!(result["output"], json!({"ran": {"value": 11}}));
        registry::unregister_component("eng-run");
    }

    /// With a node `config`, `Run` receives the decorated
    /// `{"input": …, "_config": …}` envelope.
    #[test]
    fn run_receives_decorated_config() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "run-config"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({
            "id": "mid",
            "type": "component",
            "ref": "eng-cfg",
            "config": {"mode": "strict"}
        }))
        .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();
        wf.add_connect("mid".into(), "out".into()).unwrap();

        let (comp, _) = run_component("eng-cfg", run_marker);
        registry::register_component(Arc::new(comp));

        let result = wf.run(&rt, json!({"value": 3}), None).unwrap();
        assert_eq!(result["output"]["ran"]["input"], json!({"value": 3}));
        assert_eq!(
            result["output"]["ran"]["_config"],
            json!({"mode": "strict"})
        );
        registry::unregister_component("eng-cfg");
    }

    #[test]
    fn conditional_edges_follow_the_selected_branch() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "branchy"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "gate", "type": "component", "ref": "eng-gate"}))
            .unwrap();
        wf.add_component(json!({"id": "left", "type": "component", "ref": "eng-left"}))
            .unwrap();
        wf.add_component(json!({"id": "right", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "gate".into()).unwrap();
        wf.add_condition_connect("gate".into(), "left".into(), "go".into())
            .unwrap();
        wf.add_condition_connect("gate".into(), "right".into(), "stop".into())
            .unwrap();

        let (gate, _) = component("eng-gate", branch);
        let (left, left_calls) = component("eng-left", tag);
        registry::register_component(Arc::new(gate));
        registry::register_component(Arc::new(left));

        // branch=go -> the "go" edge fires, the "stop" edge does not.
        let result = wf.run(&rt, json!({"branch": "go"}), None).unwrap();
        assert_eq!(left_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            result["nodes"]["left"],
            json!({"tagged": {"_branch": "go"}})
        );
        assert!(result["nodes"].get("right").is_none());

        // branch=stop -> only the output node runs.
        let result = wf.run(&rt, json!({"branch": "stop"}), None).unwrap();
        assert_eq!(left_calls.load(Ordering::SeqCst), 1, "left must not re-run");
        assert!(result["nodes"].get("right").is_some());
        assert_eq!(result["output_node"], "right");

        registry::unregister_component("eng-gate");
        registry::unregister_component("eng-left");
    }

    #[test]
    fn nested_workflow_is_depth_bounded() {
        let rt = runtime();
        // max nesting depth is clamped to [0, 10]; 0 forbids any sub-workflow.
        let outer = workflow(json!({"card": {"id": "outer"}, "workflow_max_nesting_depth": 0}));
        outer
            .add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        outer
            .add_component(json!({"id": "sub", "type": "workflow", "ref": "eng-sub"}))
            .unwrap();
        outer.add_connect("in".into(), "sub".into()).unwrap();

        let inner = workflow(json!({"card": {"id": "inner"}}));
        inner
            .add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        registry::register_workflow("eng-sub", Arc::new(inner));

        let error = outer.run(&rt, json!({}), None).unwrap_err();
        assert!(
            error.contains("exceeds workflow_max_nesting_depth"),
            "{error}"
        );

        // Depth 1 allows exactly one level.
        let outer = workflow(json!({"card": {"id": "outer"}, "workflow_max_nesting_depth": 1}));
        outer
            .add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        outer
            .add_component(json!({"id": "sub", "type": "workflow", "ref": "eng-sub2"}))
            .unwrap();
        outer.add_connect("in".into(), "sub".into()).unwrap();
        let leaf = workflow(json!({"card": {"id": "leaf"}}));
        leaf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        registry::register_workflow("eng-sub2", Arc::new(leaf));
        let result = outer.run(&rt, json!({"v": 1}), None).unwrap();
        assert_eq!(result["steps"], 2);
        assert_eq!(result["output"], json!({"v": 1}));
        registry::unregister_workflow("eng-sub");
        registry::unregister_workflow("eng-sub2");
    }

    #[test]
    fn events_are_emitted_and_can_cancel_the_run() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "events"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "out".into()).unwrap();

        let seen = std::sync::Mutex::new(Vec::new());
        let sink = |event: Value| {
            seen.lock()
                .unwrap()
                .push(event["phase"].as_str().unwrap().to_string());
            true
        };
        wf.run(&rt, json!({"v": 1}), Some(&sink)).unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["node_start", "node_end", "node_start", "node_end"]
        );

        let stop = |_event: Value| false;
        let error = wf.run(&rt, json!({"v": 1}), Some(&stop)).unwrap_err();
        assert!(error.starts_with(CANCELLED), "{error}");
    }

    #[test]
    fn missing_component_is_reported() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "missing"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "ghost", "type": "component", "ref": "nope"}))
            .unwrap();
        wf.add_connect("in".into(), "ghost".into()).unwrap();
        let error = wf.run(&rt, json!({}), None).unwrap_err();
        assert!(
            error.contains("component 'nope' is not registered"),
            "{error}"
        );
    }

    #[test]
    fn explicit_start_nodes_override_auto_detection() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "explicit"}}));
        wf.add_component(json!({"id": "a", "type": "output"}))
            .unwrap();
        wf.add_component(json!({"id": "b", "type": "output"}))
            .unwrap();
        wf.add_start_node("b".into()).unwrap();
        let result = wf.run(&rt, json!({"pick": "b"}), None).unwrap();
        assert_eq!(result["steps"], 1);
        assert_eq!(result["output_node"], "b");
        assert!(result["nodes"].get("a").is_none());
    }

    #[test]
    fn node_config_is_merged_under_underscore_config() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "cfg"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({
            "id": "obs",
            "type": "component",
            "ref": "eng-merge",
            "config": {"region": "tv-home"}
        }))
        .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "obs".into()).unwrap();
        wf.add_connect("obs".into(), "out".into()).unwrap();

        let (component, _) = component("eng-merge", tag);
        registry::register_component(Arc::new(component));
        let result = wf.run(&rt, json!({"frame": 1}), None).unwrap();
        assert_eq!(
            result["nodes"]["obs"],
            json!({"tagged": {"input": {"frame": 1}, "_config": {"region": "tv-home"}}})
        );
        registry::unregister_component("eng-merge");
    }

    #[test]
    fn cycles_are_bounded_by_max_steps() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "cycle"}}));
        wf.add_component(json!({"id": "a", "type": "component", "ref": "eng-loop"}))
            .unwrap();
        wf.add_connect("a".into(), "a".into()).unwrap();
        // A self-loop has no entry point, so the start node is explicit.
        wf.add_start_node("a".into()).unwrap();
        // Constant output: the payload must not grow, so the only thing that
        // can stop the loop is the MAX_STEPS guard.
        let (component, _) = component("eng-loop", constant);
        registry::register_component(Arc::new(component));
        let error = wf.run(&rt, json!({}), None).unwrap_err();
        assert!(error.contains("possible cycle"), "{error}");
        registry::unregister_component("eng-loop");
    }
}
