//! Workflow bridge for `com.openjiuwen.jni.JniWorkflow` (C39.1).
//!
//! # Origin
//!
//! Python's workflow surface (`openjiuwen/core/workflow/workflow.py`) reaches
//! Java through this bridge: `Workflow.invoke` (`workflow.py:328-416`),
//! `Workflow.stream` (`:418-476`), `Workflow.draw` (`:471-500`, C37.2), and
//! the construction calls `set_start_comp` (`:136-167`),
//! `add_workflow_comp` (`:169-217`), `set_end_comp` (`:219-277`),
//! `add_connection` (`:279-293`), `add_conditional_connection` (`:311-326`).
//!
//! Until C39 the Java tree carried these as **BLOCKED** stubs:
//! `Runner.runWorkflow` / `runWorkflowStreaming` threw
//! `UnsupportedOperationException("workflow engine retained in java per
//! R-2/R-3 (not sunk to rust core)")`. Two seams that C39 needs were opened
//! earlier: C38.1 added `session::create_workflow_session` (the `Workflow`
//! execution entry points take a session the crate could not otherwise
//! construct) and C38.2a added [`CallbackComponent`] / [`WorkflowNodeBody`]
//! (a host node body — no crate outside `openjiuwen-core` can implement a
//! native component). This file is the second consumer of both, after
//! `crates/openjiuwen-capi/src/workflow.rs` (C38.2b).
//!
//! # The Java-facing contract
//!
//! A Java workflow **builds itself here, call by call**, and stores the
//! result under an integer handle:
//!
//! | Java (`JniWorkflow`) | Rust |
//! |---|---|
//! | `nativeCreate(cardJson)` | [`WorkflowCard`] → a handle in [`WORKFLOW_REGISTRY`] |
//! | `nativeSetStartComp` / `nativeAddComponent` / `nativeSetEndComp` | a [`CallbackComponent`] over the Java callback |
//! | `nativeAddConnection` / `nativeAddStreamConnection` | `Workflow::add_connection` / `add_stream_connection` |
//! | `nativeAddConditionalConnection` | `Workflow::add_conditional_connection` + a [`JniRouterSelector`] |
//! | `nativeInvoke` / `nativeStream` | `Workflow::invoke` / `stream` |
//! | `nativeDraw` | `Workflow::draw` |
//! | `nativeRelease` | drop the handle |
//!
//! `nativeCreate` is the only entry with no error channel: an unreadable card
//! (malformed JSON, or a value that is not a JSON object) answers `0`, and a
//! `0` handle is reported as unknown by every other call. Every other native
//! answers its payload — `"ok"` for a builder, a JSON document for a run or a
//! stream, Mermaid source for a draw — or an error object carrying a code in
//! the 182200 family; `nativeRelease` answers nothing.
//!
//! Two Java interfaces carry the callbacks:
//!
//! - [`JniWorkflowComponent`](../java/com/openjiuwen/jni/JniWorkflowComponent.java)
//!   — `String invoke(String inputsJson)`; the node's output is the returned
//!   JSON. A Java component instance is adapted to this shape **on the Java
//!   side** (see the Java shell's `Workflow.addWorkflowComp` overloads), so
//!   this bridge only ever sees JSON.
//! - [`JniWorkflowRouter`](../java/com/openjiuwen/jni/JniWorkflowRouter.java)
//!   — `String select(String sourceOutputJson)`; the returned string is one
//!   target comp id, a JSON array of comp ids, or empty for "fire nothing".
//!
//! # Divergences from Python (documented)
//!
//! 1. **Node bodies are JSON-in / JSON-out.** Python's components are Python
//!    objects with `invoke(inputs, session, context)`; here a node body is a
//!    Java callback that sees the engine's projected `inputs` and returns the
//!    output value. No session and no context cross the boundary — the same
//!    restriction C38.2a's seam imposes, so the public surface of
//!    `openjiuwen-core`'s node contract stays closed.
//! 2. **Inputs are projected by the engine through `inputs_schema`.** Unlike
//!    the capi adapters (whose host has no schema to declare and therefore
//!    hand payloads over through a run cell — capi module docs, divergence 2),
//!    a Java caller passes the schema it already has: Java's `Workflow`
//!    forwards the `inputsSchema` argument its `agent-core-java`-compatible
//!    signatures already carried. A node registered without one receives
//!    `Null` (`graph/vertex.rs::pre_invoke`, Python `vertex.py:421-432`).
//! 3. **A router sees the source node's output, not the session.** Python's
//!    `add_conditional_connection` accepts a callable over the *session*
//!    (`BaseWorkflow.add_conditional_connection` wraps it in a `RouterSession`)
//!    and a `BranchRouter` gets `set_session` at compile time. The selector
//!    seam here takes no arguments at all (`graph/pregel/router.rs:107`), so
//!    the source's last recorded output is passed to the Java router instead —
//!    which is also what the C++ capi bridge settled on.
//! 4. **Handles are process-global integers.** Python/Java pass workflow
//!    objects around; the boundary passes an `i64`. `nativeRelease` (and the
//!    Java shell's `AutoCloseable`) frees the entry.
//! 5. **The session argument collapses to a session id.** Python threads a
//!    session object with env/resume semantics; `Runner.runWorkflow`'s `session`
//!    parameter (a `String` id, an `AgentSessionApi`, a `BaseSession` or
//!    `null`) is reduced to its id by the Java shell, because
//!    [`create_workflow_session`] only takes an id (C38.1's divergence).
//! 6. **Every `invoke` runs on a fresh session**, so the engine's
//!    `WORKFLOW_STARTED` / `WORKFLOW_FINISHED` hooks fire per run — the same
//!    behaviour the capi bridge documents (its divergence 6).
//! 7. **Callback calls attach the calling thread to the JVM** and run off the
//!    tokio worker pool (`spawn_blocking`), mirroring
//!    [`crate::jni_callback_tool`] — a Java component is a blocking call from
//!    the runtime's point of view, and A2A-backed components can hold it for
//!    seconds.
//! 8. **`draw` renders Mermaid only, and only through the drawable gate.**
//!    Python's `output_format` kwarg never got a second arm (C37.2), so the
//!    Java shell's `draw` overloads all land here. The shadow graph itself is
//!    gated on `WORKFLOW_DRAWABLE` **at construction time** (Python
//!    `_workflow.py:152-156`), so a workflow built without it draws the empty
//!    string — Python's own arm, not a Rust gap. Note also that a host
//!    component contributes a plain node
//!    (`drawable.rs::add_node`'s fallback arm); the richer shapes (loop
//!    subgraphs, sub-workflows, branch labels) only appear for the engine's own
//!    components, and the branch labels for a Java router come from the
//!    `branchTargetsJson` the Java shell declares.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jlong, jstring};
use jni::JNIEnv;
use serde_json::{Map, Value};

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::graph::executable::Router;
use openjiuwen_core::graph::pregel::router::{DrawableBranchRouter, Selector};
use openjiuwen_core::graph::{ComponentAbility, EdgeSource};
use openjiuwen_core::session::{create_workflow_session, OutputSchema, StreamMode};
use openjiuwen_core::workflow::visualization::mermaid::ExpandSubgraph;
use openjiuwen_core::workflow::{
    AddWorkflowCompArgs, CallbackComponent, Workflow, WorkflowCard, WorkflowNodeBody,
    WorkflowOutput,
};

use crate::helpers::{extract_jstring, jni_error_json, jni_ok_json, new_jstring};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniWorkflow";

/// Error code family for this bridge (182200+; `jni_runner` owns 182100s).
const ERR_INVALID_HANDLE: i32 = 182201;
const ERR_BUILD: i32 = 182202;
const ERR_JVM: i32 = 182203;

// ---------------------------------------------------------------------------
// Handle registry
// ---------------------------------------------------------------------------

/// The per-run "last output of every node" cell. Cleared at the start of each
/// run; written by [`JniComponentBody`], read by [`JniRouterSelector`]
/// (divergence 3).
#[derive(Clone, Default)]
struct NodeOutputs(Arc<Mutex<HashMap<String, Value>>>);

impl NodeOutputs {
    fn record(&self, comp_id: &str, value: Value) {
        lock_poison_free(&self.0).insert(comp_id.to_string(), value);
    }

    fn get(&self, comp_id: &str) -> Option<Value> {
        lock_poison_free(&self.0).get(comp_id).cloned()
    }

    fn clear(&self) {
        lock_poison_free(&self.0).clear();
    }
}

/// One registered workflow: the builder state plus the output cell routers
/// read from.
struct WorkflowEntry {
    workflow: Mutex<Workflow>,
    outputs: NodeOutputs,
}

impl WorkflowEntry {
    fn new(card: WorkflowCard) -> Self {
        Self {
            workflow: Mutex::new(Workflow::new(card)),
            outputs: NodeOutputs::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Workflow> {
        lock_poison_free(&self.workflow)
    }

    fn add_component(
        &self,
        comp_id: &str,
        body: Arc<dyn WorkflowNodeBody>,
        args: AddWorkflowCompArgs,
    ) -> Result<(), BaseError> {
        let component = CallbackComponent::new(body);
        self.lock()
            .add_workflow_comp(comp_id, &component, args)
            .map(|_| ())
    }

    fn set_start_comp(
        &self,
        comp_id: &str,
        body: Arc<dyn WorkflowNodeBody>,
        inputs_schema: Option<Value>,
        outputs_schema: Option<Value>,
        name: Option<String>,
    ) -> Result<(), BaseError> {
        let component = CallbackComponent::new(body);
        self.lock()
            .set_start_comp(
                comp_id,
                &component,
                inputs_schema,
                outputs_schema,
                name.as_deref(),
            )
            .map(|_| ())
    }

    #[allow(clippy::too_many_arguments)]
    fn set_end_comp(
        &self,
        comp_id: &str,
        body: Arc<dyn WorkflowNodeBody>,
        inputs_schema: Option<Value>,
        outputs_schema: Option<Value>,
        stream_inputs_schema: Option<Value>,
        stream_outputs_schema: Option<Value>,
        response_mode: Option<String>,
        name: Option<String>,
    ) -> Result<(), BaseError> {
        let component = CallbackComponent::new(body);
        self.lock()
            .set_end_comp(
                comp_id,
                &component,
                inputs_schema,
                outputs_schema,
                stream_inputs_schema,
                stream_outputs_schema,
                response_mode.as_deref(),
                name.as_deref(),
            )
            .map(|_| ())
    }

    fn add_connection(&self, source: EdgeSource, target: &str) -> Result<(), BaseError> {
        self.lock().add_connection(source, target).map(|_| ())
    }

    fn add_stream_connection(&self, source: &str, target: &str) -> Result<(), BaseError> {
        self.lock()
            .add_stream_connection(source, target)
            .map(|_| ())
    }

    fn add_conditional_connection(&self, source: &str, router: Router) -> Result<(), BaseError> {
        self.lock()
            .add_conditional_connection(source, router)
            .map(|_| ())
    }

    fn clear_outputs(&self) {
        self.outputs.clear();
    }

    fn draw(&self, title: &str, expand: ExpandSubgraph) -> Result<String, BaseError> {
        self.lock().draw(title, expand, false)
    }

    async fn invoke(
        &self,
        inputs: Value,
        session_id: Option<&str>,
    ) -> Result<WorkflowOutput, BaseError> {
        self.clear_outputs();
        let session = create_workflow_session(session_id);
        self.lock().invoke(inputs, session, None).await
    }

    async fn stream(
        &self,
        inputs: Value,
        session_id: Option<&str>,
        modes: Option<Vec<StreamMode>>,
    ) -> Result<Vec<OutputSchema>, BaseError> {
        self.clear_outputs();
        let session = create_workflow_session(session_id);
        let mut chunks: Vec<OutputSchema> = Vec::new();
        self.lock()
            .stream(inputs, session, None, modes, |chunk: OutputSchema| {
                chunks.push(chunk);
            })
            .await?;
        Ok(chunks)
    }
}

lazy_static::lazy_static! {
    /// Live workflow handles. A `jlong` is the key; ids start at 1 so that 0
    /// can never be a valid handle.
    static ref WORKFLOW_REGISTRY: Mutex<HashMap<i64, Arc<WorkflowEntry>>> =
        Mutex::new(HashMap::new());
}

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);

/// A poisoned lock is recovered rather than propagated: the guarded data is a
/// workflow graph, and a panic elsewhere must not turn every later call into a
/// failure (no-panic rule — production code never `unwrap`s).
fn lock_poison_free<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn registry() -> MutexGuard<'static, HashMap<i64, Arc<WorkflowEntry>>> {
    lock_poison_free(&WORKFLOW_REGISTRY)
}

/// Resolve a handle, or the "unknown handle" error the Java shell reports.
fn entry_of(handle: i64) -> Result<Arc<WorkflowEntry>, BaseError> {
    registry().get(&handle).cloned().ok_or_else(|| {
        build_error(
            StatusCode::Error,
            format!("unknown workflow handle {handle}"),
        )
    })
}

fn base_error(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::Error, message.into())
}

// ---------------------------------------------------------------------------
// The host callbacks
// ---------------------------------------------------------------------------

/// A node body backed by a Java `JniWorkflowComponent`.
struct JniComponentBody {
    comp_id: String,
    callback: Arc<GlobalRef>,
    outputs: NodeOutputs,
}

#[async_trait]
impl WorkflowNodeBody for JniComponentBody {
    async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
        let output = call_java_component(&self.callback, &inputs).await?;
        self.outputs.record(&self.comp_id, output.clone());
        Ok(output)
    }
}

/// A conditional-edge selector backed by a Java `JniWorkflowRouter`.
struct JniRouterSelector {
    source: String,
    router: Arc<GlobalRef>,
    outputs: NodeOutputs,
    /// Declared `(target, label)` pairs — the visualizer probe only
    /// (`Selector::drawable_branch_targets`); routing itself is decided by the
    /// Java callback.
    drawable: Option<DrawableBranchRouter>,
}

#[async_trait]
impl Selector for JniRouterSelector {
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        let source_output = self.outputs.get(&self.source).unwrap_or(Value::Null);
        let selection = call_java_router(&self.router, &source_output).await?;
        parse_router_selection(&selection)
    }

    fn drawable_branch_targets(&self) -> Option<DrawableBranchRouter> {
        self.drawable.clone()
    }
}

/// The Java router's return value, normalised into the selector's target list
/// (divergence 3): `""` → no edge fires, `"a"` → one target, `["a","b"]` →
/// two.
fn parse_router_selection(selection: &str) -> Result<Vec<String>, BaseError> {
    let trimmed = selection.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        let parsed: Value = serde_json::from_str(trimmed).map_err(|e| {
            base_error(format!(
                "workflow router returned invalid JSON array `{trimmed}`: {e}"
            ))
        })?;
        let targets = parsed.as_array().ok_or_else(|| {
            base_error(format!("workflow router must return an array: `{trimmed}`"))
        })?;
        let mut selected = Vec::with_capacity(targets.len());
        for target in targets {
            match target.as_str() {
                Some(id) if !id.is_empty() => selected.push(id.to_string()),
                _ => {
                    return Err(base_error(format!(
                        "workflow router array entries must be non-empty strings: `{trimmed}`"
                    )))
                }
            }
        }
        return Ok(selected);
    }
    Ok(vec![trimmed.to_string()])
}

// ---------------------------------------------------------------------------
// Java calls
// ---------------------------------------------------------------------------

/// Attach the current thread and hand `payload_json` to a Java callback method
/// with the `(Ljava/lang/String;)Ljava/lang/String;` shape, returning its
/// reply. Shared by the node body and the router (both interfaces are
/// single-method JSON bridges).
async fn call_java_string_callback(
    callback: &Arc<GlobalRef>,
    method: &'static str,
    payload_json: String,
    what: &'static str,
) -> Result<String, BaseError> {
    let callback = Arc::clone(callback);
    // `spawn_blocking` (not `block_in_place`): a Java component may block for
    // seconds (LLM/A2A-backed nodes), and pinning a worker thread would stall
    // the runtime's other tasks — the same reasoning as `JniCallbackTool`.
    tokio::task::spawn_blocking(move || {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(base_error("JVM not initialized"));
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }
            .map_err(|e| base_error(format!("failed to reconstruct JavaVM: {e}")))?;
        let mut env = vm
            .attach_current_thread_permanently()
            .map_err(|e| base_error(format!("failed to attach to JVM: {e}")))?;

        let j_payload = env
            .new_string(&payload_json)
            .map_err(|e| base_error(format!("failed to create JNI string: {e}")))?;
        let reply = env
            .call_method(
                callback.as_ref(),
                method,
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&j_payload.into())],
            )
            .map_err(|e| base_error(format!("Java {what} callback failed: {e}")))?;
        let reply_object = reply
            .l()
            .map_err(|e| base_error(format!("Java {what} callback returned a non-object: {e}")))?;
        if reply_object.is_null() {
            return Ok(String::new());
        }
        let reply_string = JString::from(reply_object);
        env.get_string(&reply_string)
            .map(|s| s.into())
            .map_err(|e| base_error(format!("Java {what} callback returned a non-string: {e}")))
    })
    .await
    .map_err(|e| base_error(format!("Java {what} callback task failed: {e}")))?
}

async fn call_java_component(
    callback: &Arc<GlobalRef>,
    inputs: &Value,
) -> Result<Value, BaseError> {
    let payload = serde_json::to_string(inputs)
        .map_err(|e| base_error(format!("failed to serialize node inputs: {e}")))?;
    let reply = call_java_string_callback(callback, "invoke", payload, "component").await?;
    if reply.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&reply).map_err(|e| {
        base_error(format!(
            "Java component returned invalid JSON `{reply}`: {e}"
        ))
    })
}

async fn call_java_router(
    callback: &Arc<GlobalRef>,
    source_output: &Value,
) -> Result<String, BaseError> {
    let payload = serde_json::to_string(source_output)
        .map_err(|e| base_error(format!("failed to serialize router inputs: {e}")))?;
    call_java_string_callback(callback, "select", payload, "router").await
}

// ---------------------------------------------------------------------------
// JSON argument parsing
// ---------------------------------------------------------------------------

/// Parse a [`WorkflowCard`] out of the Java shell's JSON. Unknown fields are
/// ignored; a missing `id` keeps [`WorkflowCard::default`]'s generated id.
///
/// `None` means the argument could not be read — malformed JSON, or a value
/// that is not a JSON object. An empty argument is the default card (the Java
/// shell passes `""` when the caller registered no card). A card that cannot be
/// read is a hard failure: silently inventing one would give a Java caller a
/// nameless workflow for a typo'd card.
fn card_from_json(card_json: &str) -> Option<WorkflowCard> {
    if card_json.trim().is_empty() {
        return Some(WorkflowCard::default());
    }
    let parsed: Value = serde_json::from_str(card_json).ok()?;
    let object = parsed.as_object()?;
    let mut card = WorkflowCard::default();
    if let Some(id) = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        card.id = id.to_string();
    }
    if let Some(name) = object.get("name").and_then(Value::as_str) {
        card.name = name.to_string();
    }
    if let Some(description) = object.get("description").and_then(Value::as_str) {
        card.description = description.to_string();
    }
    if let Some(version) = object.get("version").and_then(Value::as_str) {
        card.version = version.to_string();
    }
    if let Some(input_params) = object.get("input_params").filter(|v| !v.is_null()) {
        card.input_params = Some(input_params.clone());
    }
    Some(card)
}

fn object_of(json: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn schema_field(object: &Map<String, Value>, key: &str) -> Option<Value> {
    object.get(key).filter(|value| !value.is_null()).cloned()
}

fn string_field(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The lowercase wire name → [`ComponentAbility`] (the enum is
/// `Serialize`-only — `graph/io.rs:38`).
fn ability_of(name: &str) -> Option<ComponentAbility> {
    match name {
        "invoke" => Some(ComponentAbility::Invoke),
        "stream" => Some(ComponentAbility::Stream),
        "collect" => Some(ComponentAbility::Collect),
        "transform" => Some(ComponentAbility::Transform),
        _ => None,
    }
}

/// Parse the Java shell's `argsJson` into the engine's registration args. The
/// field names are the Rust snake_case ones (the shell serializes
/// `AddWorkflowCompArgs` with a SNAKE_CASE mapper, exactly like
/// `nativeSetConfig` does for `RunnerConfig`).
fn add_args_from_json(args_json: &str) -> AddWorkflowCompArgs {
    let object = object_of(args_json);
    let mut args = AddWorkflowCompArgs::default();
    if let Some(wait_for_all) = object.get("wait_for_all").and_then(Value::as_bool) {
        args.wait_for_all = Some(wait_for_all);
    }
    args.inputs_schema = schema_field(&object, "inputs_schema");
    args.outputs_schema = schema_field(&object, "outputs_schema");
    args.stream_inputs_schema = schema_field(&object, "stream_inputs_schema");
    args.stream_outputs_schema = schema_field(&object, "stream_outputs_schema");
    args.name = string_field(&object, "name");
    if let Some(abilities) = object.get("comp_ability").and_then(Value::as_array) {
        let parsed: Vec<ComponentAbility> = abilities
            .iter()
            .filter_map(Value::as_str)
            .filter_map(ability_of)
            .collect();
        if !parsed.is_empty() {
            args.comp_ability = Some(parsed);
        }
    }
    if let Some(max_retries) = object.get("max_retries").and_then(Value::as_i64) {
        args.max_retries = max_retries as i32;
    }
    if let Some(timeout) = object.get("timeout").and_then(Value::as_f64) {
        args.timeout = timeout;
    }
    args
}

/// `srcCompIdJson` — a JSON string (one source) or a JSON array of strings
/// (Python's `list[str]` source, [`EdgeSource::Many`]).
fn edge_source_from_json(src_json: &str) -> Result<EdgeSource, BaseError> {
    let trimmed = src_json.trim();
    if trimmed.starts_with('[') {
        let parsed: Value = serde_json::from_str(trimmed)
            .map_err(|e| base_error(format!("invalid source component list `{trimmed}`: {e}")))?;
        let ids = parsed
            .as_array()
            .ok_or_else(|| base_error(format!("source list must be an array: `{trimmed}`")))?;
        let mut sources = Vec::with_capacity(ids.len());
        for id in ids {
            match id.as_str() {
                Some(id) if !id.is_empty() => sources.push(id.to_string()),
                _ => {
                    return Err(base_error(format!(
                        "source component ids must be non-empty strings: `{trimmed}`"
                    )))
                }
            }
        }
        return Ok(EdgeSource::Many(sources));
    }
    let id = serde_json::from_str::<String>(trimmed)
        .or_else(|_| Ok::<String, serde_json::Error>(trimmed.to_string()))
        .map_err(|e| base_error(format!("invalid source component id `{trimmed}`: {e}")))?;
    Ok(EdgeSource::Single(id))
}

/// The visualizer probe's declared branch targets: `["a","b"]` (label = id) or
/// `{"a": "label a"}`.
fn drawable_branch_router(branch_targets_json: &str) -> Option<DrawableBranchRouter> {
    let parsed: Value = serde_json::from_str(branch_targets_json).ok()?;
    let mut drawable = DrawableBranchRouter::default();
    match parsed {
        Value::Array(entries) => {
            for entry in entries {
                let target = entry.as_str()?;
                drawable.targets.push(target.to_string());
                drawable.datas.push(target.to_string());
            }
        }
        Value::Object(entries) => {
            for (target, label) in entries {
                drawable.datas.push(
                    label
                        .as_str()
                        .filter(|label| !label.is_empty())
                        .unwrap_or(&target)
                        .to_string(),
                );
                drawable.targets.push(target);
            }
        }
        _ => return None,
    }
    if drawable.targets.is_empty() {
        return None;
    }
    Some(drawable)
}

/// `streamModesJson` — `["output"]`, `["output","trace"]`, `null`/`""` (the
/// engine's default). Names are case-insensitive so the Java enum's
/// `name()`/`getMode()` spellings both work.
fn stream_modes_from_json(modes_json: &str) -> Option<Vec<StreamMode>> {
    let parsed: Value = serde_json::from_str(modes_json).ok()?;
    let entries = parsed.as_array()?;
    let modes: Vec<StreamMode> = entries
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|name| match name.to_ascii_lowercase().as_str() {
            "output" => Some(StreamMode::Output),
            "trace" => Some(StreamMode::Trace),
            "custom" => Some(StreamMode::Custom),
            _ => None,
        })
        .collect();
    if modes.is_empty() {
        None
    } else {
        Some(modes)
    }
}

/// `expandSubgraphJson` — Python's `true`/`false` or an integer level.
fn expand_subgraph_from_json(expand_json: &str) -> ExpandSubgraph {
    match serde_json::from_str::<Value>(expand_json) {
        Ok(Value::Number(number)) => number
            .as_i64()
            .map(ExpandSubgraph::Level)
            .unwrap_or_default(),
        Ok(Value::Bool(flag)) => ExpandSubgraph::Bool(flag),
        _ => ExpandSubgraph::default(),
    }
}

fn session_id_of(session_id: String) -> Option<String> {
    let trimmed = session_id.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

// ---------------------------------------------------------------------------
// JNI registration + natives
// ---------------------------------------------------------------------------

/// Register the `JniWorkflow` native methods — called from `JNI_OnLoad`.
pub fn register_workflow_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)J"),
            fn_ptr: workflow_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetStartComp"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Lcom/openjiuwen/jni/JniWorkflowComponent;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_set_start_comp as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAddComponent"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Lcom/openjiuwen/jni/JniWorkflowComponent;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_add_component as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetEndComp"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Lcom/openjiuwen/jni/JniWorkflowComponent;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_set_end_comp as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAddConnection"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_add_connection as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAddStreamConnection"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_add_stream_connection as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAddConditionalConnection"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Lcom/openjiuwen/jni/JniWorkflowRouter;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_add_conditional_connection as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeInvoke"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStream"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDraw"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: workflow_native_draw as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRelease"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: workflow_native_release as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniWorkflow native methods: {}", e));
}

/// Builder calls answer `"ok"` or an error object; the Java shell turns the
/// latter into an exception.
fn ok_or_error(env: &mut JNIEnv, result: Result<(), BaseError>) -> jstring {
    match result {
        Ok(()) => new_jstring(env, "ok"),
        Err(error) => jni_error_json(env, &error.message(), ERR_BUILD),
    }
}

/// `nativeCreate` — a handle, or `0` for an unreadable card (the only native
/// here that has no error channel; a `0` handle answers
/// [`ERR_INVALID_HANDLE`] on every later call).
#[no_mangle]
pub extern "system" fn workflow_native_create(
    mut env: JNIEnv,
    _class: JClass,
    card_json: JString,
) -> jlong {
    let card = match card_from_json(&extract_jstring(&mut env, card_json)) {
        Some(card) => card,
        None => {
            log::error!("JniWorkflow.nativeCreate: unreadable workflow card JSON");
            return 0;
        }
    };
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::SeqCst);
    registry().insert(handle, Arc::new(WorkflowEntry::new(card)));
    handle
}

/// Wrap `callback` as a node body sharing the entry's output cell.
fn body_of(
    env: &mut JNIEnv,
    entry: &Arc<WorkflowEntry>,
    comp_id: &str,
    callback: &JObject,
) -> Result<Arc<dyn WorkflowNodeBody>, BaseError> {
    let callback = env
        .new_global_ref(callback)
        .map_err(|e| base_error(format!("failed to create GlobalRef: {e}")))?;
    Ok(Arc::new(JniComponentBody {
        comp_id: comp_id.to_string(),
        callback: Arc::new(callback),
        outputs: entry.outputs.clone(),
    }))
}

#[no_mangle]
pub extern "system" fn workflow_native_set_start_comp(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    comp_id: JString,
    component: JObject,
    args_json: JString,
) -> jstring {
    let comp_id = extract_jstring(&mut env, comp_id);
    let args = object_of(&extract_jstring(&mut env, args_json));
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let body = match body_of(&mut env, &entry, &comp_id, &component) {
        Ok(body) => body,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_JVM),
    };
    let result = entry.set_start_comp(
        &comp_id,
        body,
        schema_field(&args, "inputs_schema"),
        schema_field(&args, "outputs_schema"),
        string_field(&args, "name"),
    );
    ok_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn workflow_native_add_component(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    comp_id: JString,
    component: JObject,
    args_json: JString,
) -> jstring {
    let comp_id = extract_jstring(&mut env, comp_id);
    let args = add_args_from_json(&extract_jstring(&mut env, args_json));
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let body = match body_of(&mut env, &entry, &comp_id, &component) {
        Ok(body) => body,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_JVM),
    };
    let result = entry.add_component(&comp_id, body, args);
    ok_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn workflow_native_set_end_comp(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    comp_id: JString,
    component: JObject,
    args_json: JString,
) -> jstring {
    let comp_id = extract_jstring(&mut env, comp_id);
    let args = object_of(&extract_jstring(&mut env, args_json));
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let body = match body_of(&mut env, &entry, &comp_id, &component) {
        Ok(body) => body,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_JVM),
    };
    let result = entry.set_end_comp(
        &comp_id,
        body,
        schema_field(&args, "inputs_schema"),
        schema_field(&args, "outputs_schema"),
        schema_field(&args, "stream_inputs_schema"),
        schema_field(&args, "stream_outputs_schema"),
        string_field(&args, "response_mode"),
        string_field(&args, "name"),
    );
    ok_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn workflow_native_add_connection(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    source_json: JString,
    target: JString,
) -> jstring {
    let source_json = extract_jstring(&mut env, source_json);
    let target = extract_jstring(&mut env, target);
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let result = edge_source_from_json(&source_json)
        .and_then(|source| entry.add_connection(source, &target));
    ok_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn workflow_native_add_stream_connection(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    source: JString,
    target: JString,
) -> jstring {
    let source = extract_jstring(&mut env, source);
    let target = extract_jstring(&mut env, target);
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let result = entry.add_stream_connection(&source, &target);
    ok_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn workflow_native_add_conditional_connection(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    source: JString,
    router: JObject,
    branch_targets_json: JString,
) -> jstring {
    let source = extract_jstring(&mut env, source);
    let branch_targets = extract_jstring(&mut env, branch_targets_json);
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let callback = match env.new_global_ref(&router) {
        Ok(callback) => callback,
        Err(error) => {
            return jni_error_json(
                &mut env,
                &format!("failed to create GlobalRef: {error}"),
                ERR_JVM,
            )
        }
    };
    let selector: Router = Arc::new(JniRouterSelector {
        source: source.clone(),
        router: Arc::new(callback),
        outputs: entry.outputs.clone(),
        drawable: drawable_branch_router(&branch_targets),
    });
    let result = entry.add_conditional_connection(&source, selector);
    ok_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn workflow_native_invoke(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    inputs_json: JString,
    session_id: JString,
) -> jstring {
    let inputs_json = extract_jstring(&mut env, inputs_json);
    let session_id = session_id_of(extract_jstring(&mut env, session_id));
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let inputs: Value = serde_json::from_str(&inputs_json).unwrap_or(Value::Null);
    let result = crate::TOKIO_RUNTIME.block_on(entry.invoke(inputs, session_id.as_deref()));
    match result {
        Ok(output) => jni_ok_json(
            &mut env,
            &serde_json::to_value(&output).unwrap_or(Value::Null),
        ),
        Err(error) => jni_error_json(&mut env, &error.message(), ERR_BUILD),
    }
}

#[no_mangle]
pub extern "system" fn workflow_native_stream(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    inputs_json: JString,
    session_id: JString,
    stream_modes_json: JString,
) -> jstring {
    let inputs_json = extract_jstring(&mut env, inputs_json);
    let session_id = session_id_of(extract_jstring(&mut env, session_id));
    let modes = stream_modes_from_json(&extract_jstring(&mut env, stream_modes_json));
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let inputs: Value = serde_json::from_str(&inputs_json).unwrap_or(Value::Null);
    let result = crate::TOKIO_RUNTIME.block_on(entry.stream(inputs, session_id.as_deref(), modes));
    match result {
        Ok(chunks) => {
            let serialized: Vec<Value> = chunks
                .into_iter()
                .map(|chunk| serde_json::to_value(&chunk).unwrap_or(Value::Null))
                .collect();
            jni_ok_json(&mut env, &Value::Array(serialized))
        }
        Err(error) => jni_error_json(&mut env, &error.message(), ERR_BUILD),
    }
}

#[no_mangle]
pub extern "system" fn workflow_native_draw(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    title: JString,
    expand_subgraph_json: JString,
) -> jstring {
    let title = extract_jstring(&mut env, title);
    let expand = expand_subgraph_from_json(&extract_jstring(&mut env, expand_subgraph_json));
    let entry = match entry_of(handle) {
        Ok(entry) => entry,
        Err(error) => return jni_error_json(&mut env, &error.message(), ERR_INVALID_HANDLE),
    };
    let title = if title.is_empty() {
        "Workflow".to_string()
    } else {
        title
    };
    match entry.draw(&title, expand) {
        Ok(mermaid) => new_jstring(&mut env, &mermaid),
        Err(error) => jni_error_json(&mut env, &error.message(), ERR_BUILD),
    }
}

#[no_mangle]
pub extern "system" fn workflow_native_release(mut _env: JNIEnv, _class: JClass, handle: jlong) {
    registry().remove(&handle);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::workflow::{WorkflowExecutionState, WORKFLOW_DRAWABLE};

    /// A Rust stand-in for a Java component callback: returns its own marker,
    /// records what it saw, and writes the node output cell exactly as
    /// [`JniComponentBody`] does. Tests never touch the JVM.
    struct RustBody {
        marker: Value,
        seen: Mutex<Vec<Value>>,
        outputs: Option<(String, NodeOutputs)>,
    }

    impl RustBody {
        fn new(marker: Value) -> Arc<Self> {
            Arc::new(Self {
                marker,
                seen: Mutex::new(Vec::new()),
                outputs: None,
            })
        }
    }

    #[async_trait]
    impl WorkflowNodeBody for RustBody {
        async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
            lock_poison_free(&self.seen).push(inputs);
            if let Some((comp_id, outputs)) = &self.outputs {
                outputs.record(comp_id, self.marker.clone());
            }
            Ok(self.marker.clone())
        }
    }

    /// The visualizer's shadow graph only exists when `WORKFLOW_DRAWABLE` was
    /// true **at construction** (Python `_workflow.py:152-156`,
    /// `workflow_drawable_enabled`). Pinning it is process-global, so the
    /// helper serializes on its own lock and restores the previous value.
    fn with_drawable<T>(enabled: bool, body: impl FnOnce() -> T) -> T {
        static DRAWABLE_LOCK: Mutex<()> = Mutex::new(());
        let _guard = lock_poison_free(&DRAWABLE_LOCK);
        let previous = std::env::var(WORKFLOW_DRAWABLE).ok();
        if enabled {
            std::env::set_var(WORKFLOW_DRAWABLE, "true");
        } else {
            std::env::remove_var(WORKFLOW_DRAWABLE);
        }
        let result = body();
        match previous {
            Some(value) => std::env::set_var(WORKFLOW_DRAWABLE, value),
            None => std::env::remove_var(WORKFLOW_DRAWABLE),
        }
        result
    }

    #[test]
    fn card_from_json_maps_every_field() {
        let card = card_from_json(
            r#"{"id":"wf-1","name":"demo","description":"d","version":"1.2",
                "input_params":{"q":{"type":"string"}},"ignored":1}"#,
        )
        .expect("a JSON object is a readable card");
        assert_eq!(card.id, "wf-1");
        assert_eq!(card.name, "demo");
        assert_eq!(card.description, "d");
        assert_eq!(card.version, "1.2");
        assert_eq!(
            card.input_params,
            Some(serde_json::json!({"q": {"type": "string"}}))
        );
    }

    #[test]
    fn card_from_json_reads_an_empty_argument_as_the_default_card() {
        let card = card_from_json("").expect("an empty argument is the default card");
        assert!(
            !card.id.is_empty(),
            "the default card carries a generated id"
        );
        assert_eq!(card.name, "");
        assert!(card_from_json("   ").is_some());
    }

    #[test]
    fn card_from_json_rejects_what_it_cannot_read() {
        // Malformed JSON, and JSON that is not an object, are both `0` handles
        // (`workflow_native_create`), so a typo'd card never yields a
        // nameless workflow.
        assert!(card_from_json("not json at all").is_none());
        assert!(card_from_json("[1,2]").is_none());
        assert!(card_from_json("\"wf-1\"").is_none());
    }

    #[test]
    fn add_args_parse_every_field() {
        let args = add_args_from_json(
            r#"{"wait_for_all":true,
                "inputs_schema":{"q":"${start.q}"},
                "outputs_schema":{"r":"${out}"},
                "stream_inputs_schema":{"s":1},
                "stream_outputs_schema":{"t":2},
                "comp_ability":["invoke","collect","nonsense"],
                "max_retries":3,
                "timeout":12.5,
                "name":"node"}"#,
        );
        assert_eq!(args.wait_for_all, Some(true));
        assert_eq!(
            args.inputs_schema,
            Some(serde_json::json!({"q": "${start.q}"}))
        );
        assert_eq!(
            args.outputs_schema,
            Some(serde_json::json!({"r": "${out}"}))
        );
        assert_eq!(args.stream_inputs_schema, Some(serde_json::json!({"s": 1})));
        assert_eq!(
            args.stream_outputs_schema,
            Some(serde_json::json!({"t": 2}))
        );
        assert_eq!(
            args.comp_ability,
            Some(vec![ComponentAbility::Invoke, ComponentAbility::Collect])
        );
        assert_eq!(args.max_retries, 3);
        assert_eq!(args.timeout, 12.5);
        assert_eq!(args.name.as_deref(), Some("node"));
    }

    #[test]
    fn add_args_default_when_the_json_is_empty() {
        let args = add_args_from_json("");
        assert_eq!(args.wait_for_all, None);
        assert_eq!(args.max_retries, 0);
        assert_eq!(args.timeout, -1.0);
        assert_eq!(args.inputs_schema, None);
    }

    #[test]
    fn edge_source_parses_a_single_id_and_a_list() {
        assert_eq!(
            edge_source_from_json("\"a\"").ok(),
            Some(EdgeSource::Single("a".to_string()))
        );
        assert_eq!(
            edge_source_from_json(r#"["a","b"]"#).ok(),
            Some(EdgeSource::Many(vec!["a".to_string(), "b".to_string()]))
        );
        assert!(edge_source_from_json(r#"["a",3]"#).is_err());
    }

    #[test]
    fn router_selection_normalises_the_three_shapes() {
        assert_eq!(parse_router_selection("").ok(), Some(Vec::new()));
        assert_eq!(parse_router_selection("null").ok(), Some(Vec::new()));
        assert_eq!(
            parse_router_selection("target").ok(),
            Some(vec!["target".to_string()])
        );
        assert_eq!(
            parse_router_selection(r#"["a","b"]"#).ok(),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert!(parse_router_selection("[\"a\",\"\"]").is_err());
    }

    #[test]
    fn stream_modes_parse_case_insensitively() {
        assert_eq!(
            stream_modes_from_json(r#"["output"]"#),
            Some(vec![StreamMode::Output])
        );
        assert_eq!(
            stream_modes_from_json(r#"["Trace","CUSTOM"]"#),
            Some(vec![StreamMode::Trace, StreamMode::Custom])
        );
        assert_eq!(stream_modes_from_json("[]"), None);
        assert_eq!(stream_modes_from_json("null"), None);
    }

    #[test]
    fn drawable_branch_targets_accept_ids_and_labels() {
        let ids = drawable_branch_router(r#"["a","b"]"#).expect("ids");
        assert_eq!(ids.targets, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(ids.datas, ids.targets);
        let labels = drawable_branch_router(r#"{"a":"yes","b":""}"#).expect("labels");
        assert_eq!(labels.targets, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(labels.datas, vec!["yes".to_string(), "b".to_string()]);
        assert!(drawable_branch_router("[]").is_none());
    }

    #[test]
    fn expand_subgraph_accepts_bools_and_levels() {
        assert_eq!(
            expand_subgraph_from_json("true"),
            ExpandSubgraph::Bool(true)
        );
        assert_eq!(expand_subgraph_from_json("2"), ExpandSubgraph::Level(2));
        assert_eq!(
            expand_subgraph_from_json("\"nope\""),
            ExpandSubgraph::Bool(false)
        );
    }

    /// The whole builder path with Rust bodies: register a start → middle →
    /// end chain, run it, and check that the engine projected inputs through
    /// the schemas and that the output cell recorded every node.
    #[test]
    fn a_registered_workflow_runs_on_the_engine() {
        let entry = WorkflowEntry::new(card_from_json(r#"{"id":"jni-wf"}"#).expect("card"));
        let start_body = Arc::new(RustBody {
            marker: serde_json::json!({"q": 1}),
            seen: Mutex::new(Vec::new()),
            outputs: Some(("start".to_string(), entry.outputs.clone())),
        });
        let middle_body = Arc::new(RustBody {
            marker: serde_json::json!({"tagged": true}),
            seen: Mutex::new(Vec::new()),
            outputs: Some(("middle".to_string(), entry.outputs.clone())),
        });
        let end_body = Arc::new(RustBody {
            marker: serde_json::json!({"done": true}),
            seen: Mutex::new(Vec::new()),
            outputs: Some(("end".to_string(), entry.outputs.clone())),
        });

        entry
            .set_start_comp(
                "start",
                start_body.clone(),
                Some(serde_json::json!({"q": "${q}"})),
                None,
                None,
            )
            .expect("start");
        entry
            .add_component(
                "middle",
                middle_body.clone(),
                add_args_from_json(r#"{"inputs_schema":{"q":"${start.q}"}}"#),
            )
            .expect("middle");
        entry
            .set_end_comp(
                "end",
                end_body.clone(),
                Some(serde_json::json!({"tagged": "${middle.tagged}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("end");
        entry
            .add_connection(EdgeSource::Single("start".to_string()), "middle")
            .expect("start->middle");
        entry
            .add_connection(EdgeSource::Single("middle".to_string()), "end")
            .expect("middle->end");

        let output = crate::TOKIO_RUNTIME
            .block_on(entry.invoke(serde_json::json!({"q": 7}), None))
            .expect("invoke");
        assert_eq!(output.state, WorkflowExecutionState::Completed);
        assert_eq!(output.result, serde_json::json!({"done": true}));
        assert_eq!(
            lock_poison_free(&start_body.seen)[0],
            serde_json::json!({"q": 7})
        );
        assert_eq!(
            lock_poison_free(&middle_body.seen)[0],
            serde_json::json!({"q": 1})
        );
        assert_eq!(
            lock_poison_free(&end_body.seen)[0],
            serde_json::json!({"tagged": true})
        );
        assert_eq!(
            entry.outputs.get("start"),
            Some(serde_json::json!({"q": 1}))
        );
        assert_eq!(
            entry.outputs.get("middle"),
            Some(serde_json::json!({"tagged": true}))
        );
        assert_eq!(
            entry.outputs.get("end"),
            Some(serde_json::json!({"done": true}))
        );
    }

    /// The output cell is per-run: a second run starts empty and refills, so a
    /// router can never read a stale node output (divergence 3).
    #[test]
    fn the_output_cell_is_cleared_between_runs() {
        let entry = WorkflowEntry::new(card_from_json(r#"{"id":"jni-wf-2"}"#).expect("card"));
        entry.outputs.record("gone", serde_json::json!(1));
        let body = Arc::new(RustBody {
            marker: serde_json::json!({"only": true}),
            seen: Mutex::new(Vec::new()),
            outputs: Some(("only".to_string(), entry.outputs.clone())),
        });
        entry
            .set_start_comp("start", body.clone(), None, None, None)
            .expect("start");
        entry
            .set_end_comp("end", body, None, None, None, None, None, None)
            .expect("end");
        entry
            .add_connection(EdgeSource::Single("start".to_string()), "end")
            .expect("edge");
        crate::TOKIO_RUNTIME
            .block_on(entry.invoke(serde_json::json!({}), None))
            .expect("invoke");
        assert_eq!(entry.outputs.get("gone"), None);
        assert_eq!(
            entry.outputs.get("only"),
            Some(serde_json::json!({"only": true}))
        );
    }

    /// `nativeRelease` drops the entry; a later call on that handle fails with
    /// the invalid-handle error instead of panicking.
    #[test]
    fn released_handles_are_unknown() {
        let entry = Arc::new(WorkflowEntry::new(card_from_json("{}").expect("card")));
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::SeqCst);
        registry().insert(handle, Arc::clone(&entry));
        assert!(entry_of(handle).is_ok());
        registry().remove(&handle);
        let error = match entry_of(handle) {
            Err(error) => error,
            Ok(_) => panic!("a released handle must be unknown"),
        };
        assert!(
            error.message().contains("unknown workflow handle"),
            "{error}"
        );
    }

    /// `draw` reaches the C37 visualizer for a registered graph — but only
    /// when the shadow graph exists, i.e. when `WORKFLOW_DRAWABLE` was true at
    /// construction (the gate is Python's, `_workflow.py:152-156`).
    #[test]
    fn draw_renders_the_registered_graph_when_the_gate_was_open() {
        let mermaid = with_drawable(true, || {
            let entry = WorkflowEntry::new(
                card_from_json(r#"{"id":"draw-wf","name":"Draw"}"#).expect("card"),
            );
            entry
                .set_start_comp(
                    "start",
                    RustBody::new(Value::Null),
                    Some(serde_json::json!({"q": "${q}"})),
                    None,
                    None,
                )
                .expect("start");
            entry
                .set_end_comp(
                    "end",
                    RustBody::new(Value::Null),
                    Some(serde_json::json!({"q": "${start.q}"})),
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("end");
            entry
                .add_connection(EdgeSource::Single("start".to_string()), "end")
                .expect("edge");
            entry
                .draw("Draw", ExpandSubgraph::Bool(false))
                .expect("draw")
        });
        assert!(mermaid.contains("start"), "{mermaid}");
        assert!(mermaid.contains("end"), "{mermaid}");
    }

    /// With the gate closed at construction the shadow graph is absent, so
    /// `draw` returns the empty string — Python's own arm
    /// (`_workflow.py:317-321`, `engine.rs::to_mermaid`).
    #[test]
    fn draw_is_empty_when_the_gate_was_closed() {
        let mermaid = with_drawable(false, || {
            let entry = WorkflowEntry::new(card_from_json(r#"{"id":"draw-wf"}"#).expect("card"));
            entry
                .set_start_comp("start", RustBody::new(Value::Null), None, None, None)
                .expect("start");
            entry
                .draw("Draw", ExpandSubgraph::Bool(false))
                .expect("draw")
        });
        assert!(mermaid.is_empty(), "{mermaid}");
    }

    /// Invoking a workflow that registered no components completes with a
    /// `Null` result rather than erroring — the engine's own behaviour, which
    /// the Java shell surfaces as an ordinary `WorkflowOutput`.
    #[test]
    fn an_empty_workflow_completes_with_a_null_result() {
        let entry = WorkflowEntry::new(card_from_json("{}").expect("card"));
        let output = crate::TOKIO_RUNTIME
            .block_on(entry.invoke(serde_json::json!({}), None))
            .expect("invoke");
        assert_eq!(output.state, WorkflowExecutionState::Completed);
        assert_eq!(output.result, Value::Null);
    }
}
