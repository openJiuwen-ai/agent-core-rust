//! Loop components — Rust port of
//! `openjiuwen/core/workflow/components/flow/loop/loop_comp.py`
//! (v0.1.19, 489 lines).
//!
//! The loop package has two layers. This module holds the **leaf** half:
//!
//! - [`LoopType`] / [`LoopInput`] — the `loop_type` dialect and the pydantic
//!   input model `LoopComponent` validates against (`loop_comp.py:477-489`).
//! - [`EmptyExecutable`] — the no-op stand-in for the inner graph's
//!   `condition` node (`loop_comp.py:308-313`); the real condition lives on the
//!   advanced loop component's router.
//! - [`PostLoopBody`] — the inner graph's `post_body` node, which advances the
//!   round counter (`loop_comp.py:316-336`).
//! - [`LoopController`] / [`LoopBreakComponent`] — the break channel: a break
//!   node flips a flag the advanced loop component reads
//!   (`loop_comp.py:230-256`).
//! - [`LoopSetVariableComponent`] — writes a value into another node's outputs
//!   (`loop_comp.py:259-305`), which is how a loop body publishes an
//!   intermediate variable back to the loop node.
//!
//! …and the **orchestration** half (C32.2):
//!
//! - [`LoopGroup`] — the inner graph under construction: a
//!   [`BaseWorkflow`](crate::workflow::engine::BaseWorkflow) subclass that is
//!   also a node, so [`AdvancedLoopComponent`] can register it as the inner
//!   graph's `body` (`loop_comp.py:41-167`). It is the only node in the port
//!   with `loop_start_nodes` / `loop_end_nodes`, which is why
//!   [`BaseWorkflow::auto_complete_abilities_with`] exists.
//! - [`LoopComponent`] — the outer workflow's loop node: validates the group
//!   eagerly, turns the resolved `LoopInput` into a [`Condition`] and delegates
//!   to a per-invocation [`AdvancedLoopComponent`] (`loop_comp.py:170-227`).
//! - [`AdvancedLoopComponent`] — the round engine: the inner graph
//!   `START -> condition -> (body -> post_body -> condition)*` whose
//!   conditional edge is the component itself acting as a
//!   [`Selector`](crate::graph::pregel::router::Selector)
//!   (`loop_comp.py:339-474`).
//!
//! # Mapping
//!
//! | Python (`loop_comp.py`) | Rust |
//! |---|---|
//! | `LoopType` (477-481) | [`LoopType`] |
//! | `LoopInput` (484-489) | [`LoopInput`] + [`LoopInput::from_value`] |
//! | `EmptyExecutable` (308-313) | [`EmptyExecutable`] |
//! | `PostLoopBody` (316-336) | [`PostLoopBody`] |
//! | `LoopController` (230-237) | [`LoopController`] |
//! | `LoopBreakComponent` (240-256) | [`LoopBreakComponent`] |
//! | `LoopSetVariableComponent` (259-305) | [`LoopSetVariableComponent`] |
//! | `LoopGroup` (41-167) | [`LoopGroup`] (+ `impl LoopNodes`) |
//! | `LoopComponent` (170-227) | [`LoopComponent`] |
//! | `AdvancedLoopComponent` (339-474) | [`AdvancedLoopComponent`] + `LoopConditionSelector` |
//! | `BROKEN` / `CONDITION_NODE_ID` / … (33-38) | [`BROKEN`] / [`CONDITION_NODE_ID`] / … |
//!
//! # Divergences from Python
//!
//! - **`LoopGroup` is interior-mutable, and `auto_complete_abilities` grew a
//!   loop-shaped overload.** `on_invoke` must compile the embedded
//!   `BaseWorkflow` (`&mut`) out of the `&self` an [`Executable`] call hands
//!   out, so the base sits behind a `Mutex` (as does the per-invocation
//!   compile result). Python's `self.auto_complete_abilities()`
//!   (`loop_comp.py:150`) reaches `LoopGroup`'s own `_start_nodes` /
//!   `_end_nodes` through the same object; Rust cannot lend `&self` while the
//!   guard holds `&mut`, so `BaseWorkflow::auto_complete_abilities_with(&dyn
//!   LoopNodes)` carries the two id slices instead (see that method's docs).
//! - **`LoopGroup.end_nodes` is split in two.** Python's `end_nodes` accepts
//!   `list[str] | str`, where the `str` arm *appends* and the `list` arm
//!   *replaces* (`loop_comp.py:86-96`). Rust has no overloading, so `&str`
//!   lives on [`LoopGroup::end_comp`] and only the replacing `list` form keeps
//!   the `end_nodes` name (`start_nodes` is `list`-only upstream and stays
//!   whole). Same treatment for the `start_comp` / `start_nodes` pair.
//! - **`LoopGroup._drawable.set_break_node` is not ported** (`loop_comp.py:70`)
//!   — the visualization half lands in C37.
//! - **`LoopGroup`'s `LoopNodes` impl replaces Python's attribute probe.** The
//!   loop rules in `_workflow.py:369-380` read `getattr(self, '_start_nodes',
//!   None) or []`; the Rust seam is the typed trait (engine.rs rule 1-3
//!   decision).
//! - **`AdvancedLoopComponent` is constructed in three phases.** Python's
//!   `__init__` hands `self` to both `break_node.set_controller` and
//!   `add_conditional_edges`; Rust cannot mint an `Arc<Self>` inside a
//!   constructor, so [`AdvancedLoopComponent::new`] builds the graph, publishes
//!   the `Arc`, then wires the break nodes and installs `LoopConditionSelector`.
//!   The selector holds a `Weak` owner to break the
//!   `component -> graph -> router -> component` cycle Python's GC reclaims.
//! - **`LoopComponent.invoke` re-carries an inner interrupt by hand.**
//!   [`ComponentExecutable::invoke`] returns a `BaseError`, so Python's
//!   `except GraphInterrupt: raise` (loop_comp.py:215) cannot simply re-raise:
//!   the port converts the `GraphError::Interrupt` back with
//!   [`GraphError::into_base_error`] (the signal rides the error's source) and
//!   the blanket `Executable` impl lifts it out again — same value, same
//!   variant. `Err(GraphError::Execution(..))` still passes through unwrapped
//!   (Python's `except BaseError: raise`) and the remaining control-flow
//!   variants become `COMPONENT_LOOP_EXECUTION_ERROR`.
//! - **Session/state `None` arms return typed errors instead of raising
//!   `AttributeError`.** `AdvancedLoopComponent.is_broken` / `break_loop`
//!   (`loop_comp.py:435-442`) dereference `self._node_session`
//!   unconditionally; the port reads "no session" as "not broken" / a no-op,
//!   and `AdvancedLoopComponent::atomic_invoke`'s missing-session guard
//!   reproduces Python's `GRAPH_STATE_COMMIT_ERROR` "session is None" instead.
//!   [`LoopGroup::on_invoke`]'s "no parent session" guard stands in for the
//!   `NodeSession(None, …)` `AttributeError` on the same path.
//! - **`INDEX` is read as an integer or re-initialized.** Python's
//!   `_condition_invoke` tests only `if index is None` and would `TypeError` on
//!   any other value; the port treats a missing, null *or* non-integer value as
//!   "not started yet" (only this function writes the key, always as `0`,
//!   `i + 1` or an explicit null).
//! - **`ExpressionCondition(None)` becomes an empty expression.** Python's
//!   `LoopInput.bool_expression` defaults to `""`, and the `None` case (an
//!   explicit `null` on a non-bool) reaches `ExpressionCondition(None)`, which
//!   fails at evaluation time rather than construction; the port passes the
//!   empty string, which fails at the same point.
//! - **`ArrayConditionInSession(None)` becomes the empty map.**
//!   `loop_array` is `Optional[Dict]`, so an explicit `null` reaches the
//!   constructor upstream; the Rust `ArrayConditionInSession::new` takes the
//!   map, and the port maps `null` → `{}` before the call.
//! - **`comp=` is always a string.** Python's `comp=session.get_component_descrip()`
//!   is rendered through the status template; the port passes the façade's
//!   `component_descrip()` string as-is.
//!
//! - **`LoopInput` is a plain struct with an explicit coercion entry point.**
//!   Python gets validation, defaults and lax coercion (str→int, float→int,
//!   bool→int) from pydantic's `model_validate`; Rust has
//!   [`LoopInput::from_value`], which reproduces the *accepted* shapes but not
//!   pydantic's message text (see [`LoopInputError`]).
//! - **`LoopBreakComponent`'s controller slot is interior-mutable.**
//!   `set_controller` (`loop_comp.py:245`) is a plain attribute write upstream
//!   and is called once from `AdvancedLoopComponent.__init__`
//!   (`loop_comp.py:360-362`); Rust components are shared as `&self`, so the
//!   slot is an `Arc<Mutex<…>>` that `Clone` shares — a clone (the form the
//!   graph and the loop group each hold) still reaches the same controller.
//! - **Two dead branches around `LoopSetVariableComponent.invoke`.** The
//!   `len(keys) == 0` guard (`loop_comp.py:276-282`) is dead upstream —
//!   `str.split` never yields an empty list, so its
//!   `COMPONENT_LOOP_SET_VAR_EXECUTION_ERROR` is unreachable — and is not
//!   ported. The port's *own* guard (a `None` root session, since Rust's
//!   `BaseSession::parent` returns an `Option` where Python's returns `None`
//!   and lets `NodeSession(None, …)` raise `AttributeError`) is equally
//!   unreachable: `NodeSessionApi::inner()` is always a `NodeSession`, whose
//!   `parent()` is unconditionally `Some`. It stays as the no-panic stand-in
//!   for the `Option` the type system now demands.
//! - **`variable_mapping is None or empty` renders through `reason`.**
//!   `loop_comp.py:264-267` passes `error_msg=` while the status template is
//!   `"loop set_var params invalid, error='{reason}'"` (`codes.py:97`), so
//!   upstream leaves `{reason}` unsubstituted; the port passes the value the
//!   template asks for.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::common::constants::{CONFIG_KEY, FINISH_INDEX, INDEX, INPUTS_KEY, LOOP_ID};
use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::{Executable, ExecutableGraph};
use crate::graph::pregel::router::Selector;
use crate::graph::stream_actor::{ActorManager, StreamActorManager};
use crate::graph::{CompiledGraph, EdgeSource, GraphError, PregelGraph, Router, END, START};
use crate::session::constants::{LOOP_NUMBER_MAX_LIMIT_DEFAULT, LOOP_NUMBER_MAX_LIMIT_KEY};
use crate::session::internal::{BaseSession, BaseTraceAdapter, NodeSession, SubWorkflowSession};
use crate::session::node_session_api::NodeSessionApi;
use crate::session::state_traits::State;
use crate::session::tracer::workflow_utils::register_workflow_span_manager;
use crate::session::utils::{extract_origin_key, is_ref_path, NESTED_PATH_SPLIT};
use crate::workflow::base::{is_truthy, WorkflowCard};
use crate::workflow::components::component::{
    ComponentComposable, ComponentExecutable, WorkflowComponent,
};
use crate::workflow::components::condition::{
    AlwaysTrue, ArrayConditionInSession, Condition, ExpressionCondition, FuncCondition,
    NumberConditionInSession,
};
use crate::workflow::components::flow::r#loop::callback::{
    IntermediateLoopVarCallback, LoopCallback, LoopStage, OutputCallback,
};
use crate::workflow::config::WorkflowConfig;
use crate::workflow::engine::{AddWorkflowCompArgs, BaseWorkflow, LoopNodes};
use crate::workflow::visualization::{Drawable, DrawableGraph};
use crate::workflow::workflow::config_value;

// ---- LoopType / LoopInput (loop_comp.py:477-489) ----

/// Python `LoopType` (`loop_comp.py:477-481`) — the `str`-valued enum naming
/// the four conditions `LoopComponent` can build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopType {
    /// `"array"` — iterate while the array condition holds.
    Array,
    /// `"number"` — a fixed round count (`loop_number`).
    Number,
    /// `"always_true"` — `AlwaysTrue()`, bounded only by a `LoopBreakComponent`.
    AlwaysTrue,
    /// `"expression"` — a boolean expression or a literal bool.
    Expression,
}

impl LoopType {
    /// The Python `.value` (what `loop_input.loop_type` is compared against).
    pub fn as_str(&self) -> &'static str {
        match self {
            LoopType::Array => "array",
            LoopType::Number => "number",
            LoopType::AlwaysTrue => "always_true",
            LoopType::Expression => "expression",
        }
    }
}

/// Why [`LoopInput::from_value`] rejected a value. Python raises pydantic's
/// `ValidationError`; the text is not reproduced (the call site only carries
/// `str(e)` as the `reason` of `COMPONENT_LOOP_EXECUTION_ERROR`,
/// `loop_comp.py:214-220`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopInputError {
    /// Python: `Input should be a valid dictionary or instance of LoopInput`.
    NotAnObject,
    /// A field whose value has no faithful coercion.
    InvalidField {
        /// The pydantic field name (`loop_type`, `loop_number`, …).
        field: &'static str,
        /// What the field expected, for the rendered reason.
        expected: &'static str,
    },
}

impl std::fmt::Display for LoopInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoopInputError::NotAnObject => {
                write!(
                    f,
                    "Input should be a valid dictionary or instance of LoopInput"
                )
            }
            LoopInputError::InvalidField { field, expected } => {
                write!(f, "{field}: Input should be a valid {expected}")
            }
        }
    }
}

impl std::error::Error for LoopInputError {}

/// Python `LoopInput` (`loop_comp.py:484-489`) — the shape of the
/// `INPUTS_KEY` payload `LoopComponent` reads.
///
/// Field defaults follow pydantic: `loop_number` defaults to `Some(0)` (not
/// `None`), so the `loop_number is None` guard in `LoopComponent.invoke`
/// (`loop_comp.py:185-186`) only fires on an explicit `null`.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopInput {
    /// `loop_type: Optional[str] = ""` — `None` is an explicit null.
    pub loop_type: Option<String>,
    /// `loop_number: Optional[int] = 0`.
    pub loop_number: Option<i64>,
    /// `loop_array: Optional[Dict[str, Any]] = {}`.
    pub loop_array: Value,
    /// `bool_expression: Optional[Union[str, bool]] = ""`.
    pub bool_expression: Value,
    /// `intermediate_var: Dict[str, Union[str, Any]] = {}`.
    pub intermediate_var: Value,
}

impl Default for LoopInput {
    fn default() -> Self {
        Self {
            loop_type: Some(String::new()),
            loop_number: Some(0),
            loop_array: json!({}),
            bool_expression: json!(""),
            intermediate_var: json!({}),
        }
    }
}

impl LoopInput {
    /// Python `LoopInput.model_validate(value)` (`loop_comp.py:174`): validate
    /// an object and apply pydantic's non-strict coercion for the five fields.
    /// Unlisted keys are ignored (pydantic's default `extra="ignore"`).
    pub fn from_value(value: &Value) -> Result<Self, LoopInputError> {
        let map = value.as_object().ok_or(LoopInputError::NotAnObject)?;
        let mut input = LoopInput::default();
        if let Some(v) = map.get("loop_type") {
            input.loop_type = match v {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                _ => {
                    return Err(LoopInputError::InvalidField {
                        field: "loop_type",
                        expected: "string",
                    })
                }
            };
        }
        if let Some(v) = map.get("loop_number") {
            input.loop_number = coerce_optional_int("loop_number", v)?;
        }
        if let Some(v) = map.get("loop_array") {
            input.loop_array = require_object_or_null("loop_array", v)?;
        }
        if let Some(v) = map.get("bool_expression") {
            match v {
                Value::Null | Value::String(_) | Value::Bool(_) => {
                    input.bool_expression = v.clone()
                }
                _ => {
                    return Err(LoopInputError::InvalidField {
                        field: "bool_expression",
                        expected: "string or boolean",
                    })
                }
            }
        }
        if let Some(v) = map.get("intermediate_var") {
            input.intermediate_var = require_object("intermediate_var", v)?;
        }
        Ok(input)
    }

    /// `loop_input.loop_type == LoopType::X.as_str()`. Python compares the
    /// raw value, so an explicit `null` matches nothing.
    pub fn loop_type_is(&self, loop_type: LoopType) -> bool {
        self.loop_type.as_deref() == Some(loop_type.as_str())
    }

    /// Python's `str(loop_input.loop_type)` for the invalid-type message
    /// (`loop_comp.py:200`) — `None` renders as `"None"`.
    pub fn loop_type_display(&self) -> String {
        match &self.loop_type {
            Some(s) => s.clone(),
            None => "None".to_string(),
        }
    }
}

/// pydantic lax coercion for `Optional[int]`: `null` → `None`, bool → 0/1,
/// an integer, an integral float, or a numeric string.
fn coerce_optional_int(field: &'static str, v: &Value) -> Result<Option<i64>, LoopInputError> {
    let invalid = || LoopInputError::InvalidField {
        field,
        expected: "integer",
    };
    match v {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(i64::from(*b))),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Ok(Some(i)),
            // pydantic accepts a float only when it has no fractional part.
            None => match n.as_f64() {
                Some(f) if f.is_finite() && f.fract() == 0.0 => Ok(Some(f as i64)),
                _ => Err(invalid()),
            },
        },
        Value::String(s) => s.trim().parse::<i64>().map(Some).map_err(|_| invalid()),
        _ => Err(invalid()),
    }
}

/// pydantic coercion for `Optional[Dict[str, Any]]`.
fn require_object_or_null(field: &'static str, v: &Value) -> Result<Value, LoopInputError> {
    match v {
        Value::Null | Value::Object(_) => Ok(v.clone()),
        _ => Err(LoopInputError::InvalidField {
            field,
            expected: "object",
        }),
    }
}

/// pydantic coercion for `Dict[str, Any]` (not optional — a `null` is invalid).
fn require_object(field: &'static str, v: &Value) -> Result<Value, LoopInputError> {
    match v {
        Value::Object(_) => Ok(v.clone()),
        _ => Err(LoopInputError::InvalidField {
            field,
            expected: "object",
        }),
    }
}

// ---- EmptyExecutable (loop_comp.py:308-313) ----

/// Python `EmptyExecutable` (`loop_comp.py:308`) — the inner graph's
/// `condition` node. Its body is `pass`; the real condition is the advanced
/// loop component's router, consulted on the conditional edge that leaves this
/// node (`loop_comp.py:376`).
#[derive(Debug, Clone, Copy, Default)]
pub struct EmptyExecutable;

#[async_trait]
impl Executable for EmptyExecutable {
    /// Python `on_invoke` (`loop_comp.py:309-310`) — `pass`, i.e. `None`.
    async fn on_invoke(
        &self,
        _inputs: Value,
        _session: Arc<dyn BaseSession>,
        _ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        Ok(Value::Null)
    }

    /// Python `skip_trace` (`loop_comp.py:312-313`).
    fn skip_trace(&self) -> bool {
        true
    }
}

// ---- PostLoopBody (loop_comp.py:316-336) ----

/// Python `PostLoopBody` (`loop_comp.py:316`) — the inner graph's `post_body`
/// node, sitting between the body and the condition (`loop_comp.py:374-375`).
///
/// It owns the round counter the advanced loop component reads back
/// (`loop_comp.py:410`) and resets when the loop exits (`loop_comp.py:433`).
#[derive(Debug)]
pub struct PostLoopBody {
    /// Python `_finish_index` (starts at `-1`, `loop_comp.py:318`).
    finish_index: Mutex<i64>,
}

impl Default for PostLoopBody {
    fn default() -> Self {
        Self::new()
    }
}

impl PostLoopBody {
    pub fn new() -> Self {
        Self {
            finish_index: Mutex::new(-1),
        }
    }

    /// Python `get_finish_index` (`loop_comp.py:332-333`).
    pub fn get_finish_index(&self) -> i64 {
        *self.finish_index.lock().expect("finish index lock")
    }

    /// Python `set_finish_index` (`loop_comp.py:335-336`).
    pub fn set_finish_index(&self, finish_index: i64) {
        *self.finish_index.lock().expect("finish index lock") = finish_index;
    }
}

#[async_trait]
impl Executable for PostLoopBody {
    /// Python `on_invoke` (`loop_comp.py:320-327`): pick up a checkpointed
    /// `finish_index` from the state when present, advance, write it back and
    /// commit.
    async fn on_invoke(
        &self,
        _inputs: Value,
        session: Arc<dyn BaseSession>,
        _ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        // Python `if finish_index is not None: self._finish_index = finish_index`
        // (line 322-323). A non-integer state value would `TypeError` on the
        // `+= 1` (line 324); Rust leaves the counter untouched instead
        // (documented no-panic divergence — only this class ever writes the
        // key, always an integer).
        if let Some(v) = session.state().get(&json!(FINISH_INDEX)) {
            if let Some(index) = v.as_i64() {
                self.set_finish_index(index);
            }
        }
        let next = {
            let mut guard = self.finish_index.lock().expect("finish index lock");
            *guard += 1;
            *guard
        };
        let mut update = Map::new();
        update.insert(FINISH_INDEX.to_string(), json!(next));
        session.state().update(update).map_err(GraphError::from)?;
        session.state().commit();
        Ok(Value::Null)
    }

    /// Python `skip_trace` (`loop_comp.py:329-330`).
    fn skip_trace(&self) -> bool {
        true
    }
}

// ---- LoopController / LoopBreakComponent (loop_comp.py:230-256) ----

/// Python `LoopController` (`loop_comp.py:230`) — what a break node drives.
/// `AdvancedLoopComponent` is the only implementation (`loop_comp.py:339`).
pub trait LoopController: Send + Sync {
    /// Python `break_loop` (`loop_comp.py:232-233`).
    fn break_loop(&self);

    /// Python `is_broken` (`loop_comp.py:236-237`).
    fn is_broken(&self) -> bool;
}

/// Python `LoopBreakComponent` (`loop_comp.py:240`) — the body node that asks
/// the loop to stop after the current round.
#[derive(Clone, Default)]
pub struct LoopBreakComponent {
    /// Python `_loop_controller` (starts `None`, `loop_comp.py:243`). Shared
    /// across clones so the graph's copy and the loop group's copy agree.
    controller: Arc<Mutex<Option<Arc<dyn LoopController>>>>,
}

impl LoopBreakComponent {
    /// `LoopBreakComponent()` (`loop_comp.py:241-243`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `set_controller` (`loop_comp.py:245-246`).
    pub fn set_controller(&self, controller: Arc<dyn LoopController>) {
        *self.controller.lock().expect("controller lock") = Some(controller);
    }

    /// Python `_loop_controller` — read back for tests/introspection.
    pub fn controller(&self) -> Option<Arc<dyn LoopController>> {
        self.controller.lock().expect("controller lock").clone()
    }
}

#[async_trait]
impl ComponentExecutable for LoopBreakComponent {
    /// Python `invoke` (`loop_comp.py:248-256`): flip the controller, then
    /// return `{}`.
    async fn invoke(
        &self,
        _inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let controller = self.controller().ok_or_else(|| {
            build_error_with_kv(
                StatusCode::ComponentLoopBreakExecutionError,
                "",
                &[
                    ("reason", json!("failed to initialize loop controller")),
                    ("comp", json!(session.component_descrip())),
                ],
            )
        })?;
        controller.break_loop();
        Ok(json!({}))
    }
}

impl ComponentComposable for LoopBreakComponent {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }

    /// Python `isinstance(comp, LoopBreakComponent)` (`loop_comp.py:81`) — the
    /// promoted probe [`LoopGroup::add_workflow_comp`] collects through.
    fn as_loop_break_component(&self) -> Option<&LoopBreakComponent> {
        Some(self)
    }
}

impl WorkflowComponent for LoopBreakComponent {}

// ---- LoopSetVariableComponent (loop_comp.py:259-305) ----

/// Python `LoopSetVariableComponent` (`loop_comp.py:259`) — writes a value
/// into **another node's** outputs. A loop body uses it to publish an
/// intermediate variable back to the loop node, which is how
/// `test_loop_comp.py`'s `user_num` reaches `end_out`.
#[derive(Debug, Clone)]
pub struct LoopSetVariableComponent {
    /// Python `_variable_mapping` — `{"${target.path}": "${source.ref}" | literal}`.
    variable_mapping: Map<String, Value>,
}

impl LoopSetVariableComponent {
    /// Python `__init__` (`loop_comp.py:261-268`): an empty mapping is a
    /// parameter error.
    pub fn new(variable_mapping: Map<String, Value>) -> Result<Self, BaseError> {
        if variable_mapping.is_empty() {
            return Err(build_error_with_kv(
                StatusCode::ComponentLoopSetVarParamInvalid,
                "",
                &[("reason", json!("variable_mapping is None or empty"))],
            ));
        }
        Ok(Self { variable_mapping })
    }

    /// Python `_variable_mapping`.
    pub fn variable_mapping(&self) -> &Map<String, Value> {
        &self.variable_mapping
    }

    /// Python `generate_value` (`loop_comp.py:291-296`): a `${…}` string is
    /// resolved from the **global** state; anything else passes through.
    pub fn generate_value(session: &NodeSessionApi, value: &Value) -> Value {
        if let Value::String(text) = value {
            if is_ref_path(text) {
                let ref_str = extract_origin_key(text);
                return session
                    .get_global_state(&json!(ref_str))
                    .unwrap_or(Value::Null);
            }
        }
        value.clone()
    }

    /// Python `generate_output` (`loop_comp.py:298-305`): wrap `value` in the
    /// nested dict named by `keys` (outermost first). No keys ⇒ the value
    /// unchanged.
    pub fn generate_output(keys: &[&str], value: Value) -> Value {
        let mut output = value;
        for key in keys.iter().rev() {
            let mut wrapper = Map::new();
            wrapper.insert((*key).to_string(), output);
            output = Value::Object(wrapper);
        }
        output
    }
}

#[async_trait]
impl ComponentExecutable for LoopSetVariableComponent {
    /// Python `invoke` (`loop_comp.py:270-289`): for each entry, resolve the
    /// target node id from the left-hand reference and set that node's
    /// outputs (a fresh `NodeSession` over the **root** session).
    async fn invoke(
        &self,
        _inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        // Python `getattr(session, "_inner").parent()` (`loop_comp.py:271`).
        let root_session = session.inner().parent().ok_or_else(|| {
            build_error_with_kv(
                StatusCode::ComponentLoopSetVarExecutionError,
                "",
                &[
                    ("reason", json!("session has no parent session")),
                    ("comp", json!(session.component_descrip())),
                ],
            )
        })?;
        for (left, right) in &self.variable_mapping {
            let left_ref_str = extract_origin_key(left);
            // Python `left_ref_str.split(NESTED_PATH_SPLIT)`
            // (`loop_comp.py:274`) — never empty, so the guard at 276-282 is
            // dead (see the module divergences).
            let keys: Vec<&str> = left_ref_str.split(NESTED_PATH_SPLIT).collect();
            let node_session = NodeSession::with_id(root_session.clone(), keys[0]);
            node_session.state().set_outputs(Self::generate_output(
                &keys[1..],
                Self::generate_value(&session, right),
            ));
        }
        Ok(Value::Null)
    }
}

impl ComponentComposable for LoopSetVariableComponent {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

impl WorkflowComponent for LoopSetVariableComponent {}

// ============================ orchestration half =============================
// `loop_comp.py:33-474`: the module constants, `LoopGroup`, `LoopComponent` and
// `AdvancedLoopComponent`.

// ---- module constants (loop_comp.py:33-38) ----

/// Python `BROKEN` (`loop_comp.py:33`) — the break flag a
/// [`LoopBreakComponent`] flips and [`AdvancedLoopComponent`] reads.
pub const BROKEN: &str = "_broken";

/// Python `FIRST_IN_LOOP` (`loop_comp.py:34`). **Dead upstream** — no reader
/// in `loop_comp.py` or in the callback package; kept for line fidelity so a
/// future Python bump that starts using it is a visible diff.
pub const FIRST_IN_LOOP: &str = "_first_in_loop";

/// Python `CONDITION_NODE_ID` (`loop_comp.py:36`) — the inner graph node that
/// holds the [`EmptyExecutable`] whose outgoing conditional edge consults the
/// advanced loop component.
pub const CONDITION_NODE_ID: &str = "condition";
/// Python `BODY_NODE_ID` (`loop_comp.py:37`) — the inner graph node holding
/// the [`LoopGroup`].
pub const BODY_NODE_ID: &str = "body";
/// Python `POST_BODY_NODE_ID` (`loop_comp.py:38`) — the inner graph node
/// holding the [`PostLoopBody`].
pub const POST_BODY_NODE_ID: &str = "post_body";

/// Python's literal `"finished_stream_nodes"` (`loop_comp.py:156-160`), the
/// workflow-partition key the stream-actor manager also owns
/// (`graph/stream_actor/manager.rs`, its private `FINISHED_STREAM_NODES_KEY`).
/// The loop group is the one node that purges its own ids from it.
pub const FINISHED_STREAM_NODES: &str = "finished_stream_nodes";

// ---- local helpers ----

/// Python `type(x).__name__` for the `inputs must be a dict` message
/// (`loop_comp.py:171-172`). Only the seven JSON shapes are reachable.
fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) => {
            if n.as_i64().is_some() || n.as_u64().is_some() {
                "int"
            } else {
                "float"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Python's `int(x)` with a `(TypeError, ValueError)` fallback
/// (`loop_comp.py:177-181`): truncates a float toward zero, parses a numeric
/// string, maps a bool to 0/1, and falls back for anything else (`None`, an
/// object, a non-numeric string).
fn coerce_int_or(value: &Value, default: i64) -> i64 {
    match value {
        Value::Bool(b) => i64::from(*b),
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(default),
        Value::String(s) => s.trim().parse::<i64>().unwrap_or(default),
        _ => default,
    }
}

/// The `COMPONENT_LOOP_EXECUTION_ERROR` every `LoopComponent.invoke` failure
/// path raises (`loop_comp.py:214-220`). Python also chains `cause=e`; the
/// port carries the rendered `reason` only (the same loss as
/// [`BaseWorkflow::compile`](crate::workflow::engine::BaseWorkflow::compile)'s
/// doc note).
fn loop_execution_error(reason: String, comp: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLoopExecutionError,
        "",
        &[("reason", json!(reason)), ("comp", json!(comp))],
    )
}

// ---- LoopGroup (loop_comp.py:41-166) ----

/// Python `LoopGroup` (`loop_comp.py:41`) — a
/// [`BaseWorkflow`](crate::workflow::engine::BaseWorkflow) that doubles as a
/// graph node: [`AdvancedLoopComponent`] registers it as the inner graph's
/// `body` node (`loop_comp.py:367`).
///
/// It is the **only** node in the port carrying `loop_start_nodes` /
/// `loop_end_nodes` (`loop_comp.py:53-54`), which is what
/// [`BaseWorkflow::auto_complete_abilities_with`] exists for.
pub struct LoopGroup {
    /// The embedded `BaseWorkflow` (Python's `super().__init__()`,
    /// `loop_comp.py:44`). Behind a [`Mutex`] because
    /// [`LoopGroup::on_invoke`] needs `&mut` (the base's `compile`) out of the
    /// `&self` an [`Executable`] call hands out.
    base: Mutex<BaseWorkflow>,
    /// Python `self.compiled_graph` (`loop_comp.py:43`).
    compiled_graph: Mutex<Option<Arc<CompiledGraph>>>,
    /// Python `self.group_input_schema` (`loop_comp.py:45`) — initialized to
    /// `{}` and never written upstream either; exposed read-only.
    group_input_schema: Map<String, Value>,
    /// Python `self._break_components` (`loop_comp.py:46`), collected by
    /// [`LoopGroup::add_workflow_comp`] through the
    /// [`ComponentComposable::as_loop_break_component`] probe.
    break_components: Vec<LoopBreakComponent>,
    /// Python `self._start_nodes` (`loop_comp.py:47`).
    start_nodes: Vec<String>,
    /// Python `self._end_nodes` (`loop_comp.py:48`).
    end_nodes: Vec<String>,
    /// Python `self._node_ids` (`loop_comp.py:49`) — every component id added,
    /// in insertion order; the finished-stream purge walks it.
    node_ids: Vec<String>,
}

impl Default for LoopGroup {
    fn default() -> Self {
        Self::new()
    }
}

impl LoopGroup {
    /// Python `LoopGroup()` (`loop_comp.py:43-49`) — `super().__init__()` with
    /// no config gives `WorkflowConfig(card=WorkflowCard(id=uuid4().hex))`
    /// (`_workflow.py:145-151`), which is [`WorkflowCard::default`] plus
    /// [`WorkflowConfig::new`].
    pub fn new() -> Self {
        Self {
            base: Mutex::new(BaseWorkflow::new(
                WorkflowConfig::new(WorkflowCard::default()),
                PregelGraph::new(),
            )),
            compiled_graph: Mutex::new(None),
            group_input_schema: Map::new(),
            break_components: Vec::new(),
            start_nodes: Vec::new(),
            end_nodes: Vec::new(),
            node_ids: Vec::new(),
        }
    }

    /// Python `self.group_input_schema` (`loop_comp.py:45`).
    pub fn group_input_schema(&self) -> &Map<String, Value> {
        &self.group_input_schema
    }

    /// Python `add_workflow_comp` (`loop_comp.py:51-72`) — the
    /// [`BaseWorkflow`](crate::workflow::engine::BaseWorkflow) registration
    /// plus the loop-specific bookkeeping: reject a nested
    /// [`LoopComponent`], collect [`LoopBreakComponent`]s, record the id.
    ///
    /// The base call runs the drawable's `add_node` hook (`_workflow.py:196-197`);
    /// the `set_break_node` half that only a `LoopGroup` has follows
    /// (`loop_comp.py:83-84`).
    pub fn add_workflow_comp(
        &mut self,
        comp_id: &str,
        workflow_comp: &dyn ComponentComposable,
        args: AddWorkflowCompArgs,
    ) -> Result<&mut Self, BaseError> {
        // Python `isinstance(workflow_comp, LoopComponent)` (line 59).
        if workflow_comp.as_loop_component().is_some() {
            return Err(build_error_with_kv(
                StatusCode::ComponentLoopGroupParamInvalid,
                "",
                &[(
                    "reason",
                    json!("cannot add 'LoopComponent' to a loop group."),
                )],
            ));
        }
        self.base
            .lock()
            .expect("loop group base lock")
            .add_workflow_comp(comp_id, workflow_comp, args)?;
        // Python `isinstance(workflow_comp, LoopBreakComponent)` (line 68).
        if let Some(break_comp) = workflow_comp.as_loop_break_component() {
            self.break_components.push(break_comp.clone());
            // Python `if self._drawable and isinstance(workflow_comp,
            // LoopBreakComponent): self._drawable.set_break_node(comp_id)`
            // (loop_comp.py:83-84) — the base call above just registered the
            // node, so the id is always known here (the typed error would
            // mean the hook ran without its `add_node`).
            if let Some(drawable) = self.base.lock().expect("loop group base lock").drawable() {
                drawable.set_break_node(comp_id)?;
            }
        }
        self.node_ids.push(comp_id.to_string());
        Ok(self)
    }

    /// Python `start_nodes(nodes)` (`loop_comp.py:74-78`) — register each id
    /// through [`LoopGroup::start_comp`] (which records it), then **replace**
    /// `_start_nodes` with the given list.
    pub fn start_nodes<I, S>(&mut self, nodes: I) -> Result<&mut Self, BaseError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let nodes: Vec<String> = nodes.into_iter().map(Into::into).collect();
        for node in &nodes {
            self.start_comp(node)?;
        }
        self.start_nodes = nodes;
        Ok(self)
    }

    /// Python `start_comp` (`loop_comp.py:80-84`): also record the id in
    /// `_start_nodes` when the caller went through the `BaseWorkflow` API.
    pub fn start_comp(&mut self, start_comp_id: &str) -> Result<&mut Self, BaseError> {
        self.base
            .lock()
            .expect("loop group base lock")
            .start_comp(start_comp_id)?;
        if !self.start_nodes.iter().any(|id| id == start_comp_id) {
            self.start_nodes.push(start_comp_id.to_string());
        }
        Ok(self)
    }

    /// Python `end_nodes(nodes)` (`loop_comp.py:86-96`) — the `list` arm:
    /// register each id, then **replace** `_end_nodes`.
    ///
    /// Python's other arm — `end_nodes("loop_3")` with a bare `str` — is
    /// [`LoopGroup::end_comp`] in Rust: `str` *appends* while `list`
    /// *replaces*, and Rust has no overloading to carry both under one name
    /// (module divergences).
    pub fn end_nodes<I, S>(&mut self, nodes: I) -> Result<&mut Self, BaseError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let nodes: Vec<String> = nodes.into_iter().map(Into::into).collect();
        for node in &nodes {
            self.end_comp(node)?;
        }
        self.end_nodes = nodes;
        Ok(self)
    }

    /// Python `end_comp` (`loop_comp.py:98-103`): also record the id in
    /// `_end_nodes` when the caller went through the `BaseWorkflow` API.
    pub fn end_comp(&mut self, end_comp_id: &str) -> Result<&mut Self, BaseError> {
        self.base
            .lock()
            .expect("loop group base lock")
            .end_comp(end_comp_id)?;
        if !self.end_nodes.iter().any(|id| id == end_comp_id) {
            self.end_nodes.push(end_comp_id.to_string());
        }
        Ok(self)
    }

    /// Python `add_connection` (`_workflow.py:221-239`, delegated).
    pub fn add_connection(
        &mut self,
        src_comp_id: EdgeSource,
        target_comp_id: &str,
    ) -> Result<&mut Self, BaseError> {
        self.base
            .lock()
            .expect("loop group base lock")
            .add_connection(src_comp_id, target_comp_id)?;
        Ok(self)
    }

    /// Python `add_stream_connection` (`_workflow.py:241-253`, delegated).
    pub fn add_stream_connection(
        &mut self,
        src_comp_id: &str,
        target_comp_id: &str,
    ) -> Result<&mut Self, BaseError> {
        self.base
            .lock()
            .expect("loop group base lock")
            .add_stream_connection(src_comp_id, target_comp_id)?;
        Ok(self)
    }

    /// Python `check_validate` (`loop_comp.py:136-147`) — three
    /// `COMPONENT_LOOP_GROUP_PARAM_INVALID` reasons in Python's order: start
    /// nodes, end nodes, then an empty graph.
    pub fn check_validate(&self) -> Result<(), BaseError> {
        let invalid = |reason: &str| {
            build_error_with_kv(
                StatusCode::ComponentLoopGroupParamInvalid,
                "",
                &[("reason", json!(reason))],
            )
        };
        if self.start_nodes.is_empty() {
            return Err(invalid("missing start_nodes in loop group"));
        }
        if self.end_nodes.is_empty() {
            return Err(invalid("missing end_nodes in loop group"));
        }
        if self
            .base
            .lock()
            .expect("loop group base lock")
            .graph()
            .get_nodes()
            .is_empty()
        {
            return Err(invalid("loop group is empty (contains no nodes)"));
        }
        Ok(())
    }

    /// Python's `break_components` property (`loop_comp.py:132-134`).
    pub fn break_components(&self) -> &[LoopBreakComponent] {
        &self.break_components
    }

    /// Python's `_node_ids` — read back for the finished-stream purge.
    pub fn node_ids(&self) -> &[String] {
        &self.node_ids
    }

    /// The embedded [`BaseWorkflow`](crate::workflow::engine::BaseWorkflow),
    /// lent for inspection/tests.
    pub fn base(&self) -> std::sync::MutexGuard<'_, BaseWorkflow> {
        self.base.lock().expect("loop group base lock")
    }

    /// Python `component.loop_group.drawable.get_graph()` (`drawable.py:59`).
    ///
    /// `LoopGroup(BaseWorkflow, Executable)` (`loop_comp.py:46`), so the
    /// visualizer reaches the loop's shadow graph through the inherited
    /// `drawable` attribute. The inner engine sits behind a mutex here (C32),
    /// so the reference cannot be lent out — the accessor hands back the
    /// [`DrawableGraph`] snapshot the visualizer takes anyway (Python's
    /// `.get_graph()`), and `None` when the group was built with
    /// `WORKFLOW_DRAWABLE` off (Python would `AttributeError` on `None`
    /// `drawable`; no-panic rule).
    pub fn drawable_graph(&self) -> Option<DrawableGraph> {
        self.base().drawable().map(Drawable::get_graph)
    }
}

/// Python `getattr(self, '_start_nodes', None) or []` (`_workflow.py:369-380`)
/// — the loop-node accessor set that only a `LoopGroup` has.
impl LoopNodes for LoopGroup {
    fn loop_start_nodes(&self) -> &[String] {
        &self.start_nodes
    }
    fn loop_end_nodes(&self) -> &[String] {
        &self.end_nodes
    }
}

#[async_trait]
impl Executable for LoopGroup {
    /// Python `on_invoke` (`loop_comp.py:149-161`): complete abilities, build
    /// a sub-workflow session + actor manager, compile the inner graph, run it,
    /// then purge this group's node ids from the workflow partition's
    /// `finished_stream_nodes` list.
    ///
    /// The whole body returns `None` upstream — the inner graph's results reach
    /// the caller through the shared io partition, not through the return
    /// value.
    async fn on_invoke(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        // Python `session.parent()` (`loop_comp.py:152`) — the loop node's own
        // `NodeSession`; the Rust `SubWorkflowSession::new` re-resolves *its*
        // parent, which is exactly Python's
        // `super().__init__(session=host.parent(), node_id=host.node_id(), …)`.
        let host = session.parent().ok_or_else(|| {
            GraphError::from(build_error_with_kv(
                StatusCode::ComponentLoopExecutionError,
                "",
                &[("reason", json!("loop group has no parent session"))],
            ))
        })?;

        let (compiled, loop_session) = {
            // The guard is dropped before the `await` below: `MutexGuard` is
            // `!Send` and the `Executable::on_invoke` future must be `Send`.
            let mut base = self.base.lock().expect("loop group base lock");
            // Python `self.auto_complete_abilities()` (`loop_comp.py:150`).
            // The polymorphic call resolves to `LoopGroup`'s override only
            // because `LoopGroup` *is* a `BaseWorkflow`; the port threads the
            // two node-id slices through the `LoopNodes` seam instead.
            base.auto_complete_abilities_with(self)
                .map_err(GraphError::from)?;
            let card_id = base.config().card.id.clone();

            let host_node_id = host.node_id().unwrap_or("").to_string();
            let host_node_type = host.node_type().map(str::to_string);
            let sub = Arc::new(SubWorkflowSession::new(
                host.clone(),
                &host_node_id,
                host_node_type.as_deref(),
                &card_id,
            ));
            // Python `loop_session.config().add_workflow_config(workflow_id=…,
            // workflow_config=self._workflow_config)` (line 153-154) — the
            // config travels whole, which is what lets the session's
            // `node_config()` find the inner node specs.
            let config = config_value(base.config()).map_err(GraphError::from)?;
            sub.config()
                .add_workflow_config(&card_id, config)
                .map_err(GraphError::from)?;
            let loop_session: Arc<dyn BaseSession> = sub.clone();

            // Python `ActorManager(self._workflow_spec, self._stream_actor,
            // sub_graph=True, session=session)` (line 151). The spec exists
            // after the ability completion above.
            let spec = base.config().spec.as_ref().ok_or_else(|| {
                GraphError::from(build_error_with_kv(
                    StatusCode::ComponentLoopExecutionError,
                    "",
                    &[(
                        "reason",
                        json!("loop group spec is missing after ability completion"),
                    )],
                ))
            })?;
            let manager = Arc::new(
                StreamActorManager::new(spec, base.stream_actor(), true, &loop_session)
                    .map_err(GraphError::from)?,
            );
            sub.set_actor_manager(manager.clone());

            let actor_manager: Arc<dyn ActorManager> = manager;
            let compiled = Arc::new(
                base.compile(loop_session.clone(), ctx.cloned(), Some(actor_manager))
                    .map_err(GraphError::from)?,
            );
            *self.compiled_graph.lock().expect("compiled graph lock") = Some(compiled.clone());
            (compiled, loop_session)
        };

        compiled.invoke(inputs, loop_session).await?;

        // Python lines 156-160: drop this group's ids from the shared
        // `finished_stream_nodes` list and commit the workflow partition, so a
        // re-entry into the same group does not see a stale "already streamed".
        let mut nodes = match session.state().get_workflow(&json!(FINISHED_STREAM_NODES)) {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        for node_id in &self.node_ids {
            if let Some(pos) = nodes
                .iter()
                .position(|value| value.as_str() == Some(node_id.as_str()))
            {
                // Python `list.remove` deletes the FIRST match only.
                nodes.remove(pos);
            }
        }
        let mut update = Map::new();
        update.insert(FINISHED_STREAM_NODES.to_string(), Value::Array(nodes));
        session.state().update_and_commit_workflow_state(update);
        Ok(Value::Null)
    }

    /// Python `skip_trace` (`loop_comp.py:163-164`).
    fn skip_trace(&self) -> bool {
        true
    }

    /// Python `graph_invoker` (`loop_comp.py:166-167`).
    fn graph_invoker(&self) -> bool {
        true
    }
}

// ---- LoopComponent (loop_comp.py:170-227) ----

/// Python `LoopComponent` (`loop_comp.py:170`) — the outer workflow's loop
/// node: it validates the group once at construction and, per invocation,
/// translates the resolved `LoopInput` into a [`Condition`] and delegates to a
/// freshly built [`AdvancedLoopComponent`].
#[derive(Clone)]
pub struct LoopComponent {
    /// Python `self._loop_group` (`loop_comp.py:172`).
    loop_group: Arc<LoopGroup>,
    /// Python `self._output_schema` (`loop_comp.py:173`) — the
    /// [`OutputCallback`] format, handed to the advanced component verbatim.
    output_schema: Value,
}

impl LoopComponent {
    /// Python `__init__` (`loop_comp.py:171-175`) — the group is validated
    /// eagerly, so a malformed group fails at build time rather than at the
    /// first invoke.
    pub fn new(loop_group: Arc<LoopGroup>, output_schema: Value) -> Result<Self, BaseError> {
        loop_group.check_validate()?;
        Ok(Self {
            loop_group,
            output_schema,
        })
    }

    /// Python's `loop_group` property (`loop_comp.py:225-227`).
    pub fn loop_group(&self) -> &Arc<LoopGroup> {
        &self.loop_group
    }

    /// Python's `self._output_schema`.
    pub fn output_schema(&self) -> &Value {
        &self.output_schema
    }

    /// Python `invoke` (`loop_comp.py:177-222`), split out of the async body so
    /// the four-branch condition build reads on its own.
    fn build_condition(
        &self,
        inputs: &Value,
        session: &NodeSessionApi,
    ) -> Result<Arc<dyn Condition>, BaseError> {
        let desc = session.component_descrip().to_string();
        let obj = match inputs.as_object() {
            Some(obj) => obj,
            None => {
                // Python `raise KeyError(f"inputs must be a dict, but got
                // {type(inputs).__name__}")` (line 172).
                return Err(loop_execution_error(
                    format!("inputs must be a dict, but got {}", json_type_name(inputs)),
                    &desc,
                ));
            }
        };
        // Python `raise KeyError(f"missing required key {INPUTS_KEY}")`.
        let Some(inner) = obj.get(INPUTS_KEY) else {
            return Err(loop_execution_error(
                format!("missing required key {INPUTS_KEY}"),
                &desc,
            ));
        };
        // Python `LoopInput.model_validate(inputs.get(INPUTS_KEY))` (line 174).
        let loop_input =
            LoopInput::from_value(inner).map_err(|e| loop_execution_error(e.to_string(), &desc))?;

        if loop_input.loop_type_is(LoopType::Array) {
            // Python `ArrayConditionInSession(loop_input.loop_array)`: the
            // field is `Optional[Dict]`, and a `null` becomes the empty map
            // here (the Rust constructor takes the map, not the option).
            let arrays = loop_input
                .loop_array
                .as_object()
                .cloned()
                .unwrap_or_default();
            return Ok(Arc::new(ArrayConditionInSession::new(arrays)?));
        }
        if loop_input.loop_type_is(LoopType::Number) {
            // Python `session.get_env(LOOP_NUMBER_MAX_LIMIT_KEY) or
            // LOOP_NUMBER_MAX_LIMIT_DEFAULT` then `int(...)` with a
            // `(TypeError, ValueError)` fallback (lines 177-181).
            let raw = session
                .env(LOOP_NUMBER_MAX_LIMIT_KEY)
                .unwrap_or(Value::Null);
            let raw = if is_truthy(&raw) {
                raw
            } else {
                json!(LOOP_NUMBER_MAX_LIMIT_DEFAULT)
            };
            let max_loop_limit = coerce_int_or(&raw, i64::from(LOOP_NUMBER_MAX_LIMIT_DEFAULT));
            let Some(loop_number) = loop_input.loop_number else {
                return Err(loop_execution_error(
                    "loop_number variable not found or is None".to_string(),
                    &desc,
                ));
            };
            if loop_number > max_loop_limit {
                return Err(loop_execution_error(
                    format!("loop_number exceeds maximum limit {max_loop_limit}"),
                    &desc,
                ));
            }
            return Ok(Arc::new(NumberConditionInSession::new(loop_number)));
        }
        if loop_input.loop_type_is(LoopType::AlwaysTrue) {
            return Ok(Arc::new(AlwaysTrue));
        }
        if loop_input.loop_type_is(LoopType::Expression) {
            return match &loop_input.bool_expression {
                // Python `isinstance(loop_input.bool_expression, bool)` (line
                // 194) — a literal bool never re-parses an expression.
                Value::Bool(value) => {
                    let value = *value;
                    Ok(Arc::new(FuncCondition::new(Arc::new(move || value))))
                }
                other => Ok(Arc::new(ExpressionCondition::new(
                    other.as_str().unwrap_or(""),
                )?)),
            };
        }
        Err(loop_execution_error(
            format!(
                "invalid loop type '{}' for LoopComponent",
                loop_input.loop_type_display()
            ),
            &desc,
        ))
    }
}

#[async_trait]
impl ComponentExecutable for LoopComponent {
    /// Python `invoke` (`loop_comp.py:177-222`): validate the wrapped inputs,
    /// build the condition + callbacks, construct the advanced loop component,
    /// and hand it `{INPUTS_KEY: {}, CONFIG_KEY: <the incoming config>}`.
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let condition = self.build_condition(&inputs, &session)?;
        let desc = session.component_descrip().to_string();
        // Python lines 202-206: the output callback always runs; the
        // intermediate-var callback joins only for a non-empty mapping.
        let mut callbacks: Vec<Arc<dyn LoopCallback>> =
            vec![Arc::new(OutputCallback::new(self.output_schema.clone()))];
        let intermediate_var = inputs
            .get(INPUTS_KEY)
            .and_then(|inner| inner.get("intermediate_var"))
            .cloned()
            .unwrap_or(Value::Null);
        if is_truthy(&intermediate_var) {
            callbacks.push(Arc::new(IntermediateLoopVarCallback::new(intermediate_var)));
        }

        // Python lines 208-210.
        let advanced = AdvancedLoopComponent::new(
            Arc::clone(&self.loop_group),
            condition,
            self.loop_group.break_components().to_vec(),
            callbacks,
        )?;
        // Python `loop_component.on_invoke({INPUTS_KEY: {}, CONFIG_KEY:
        // inputs.get(CONFIG_KEY)}, getattr(session, "_inner"))` (lines 209-210)
        // — the raw `NodeSession` behind the façade, passed straight through.
        let incoming = inputs
            .as_object()
            .and_then(|obj| obj.get(CONFIG_KEY))
            .cloned();
        let node: Arc<dyn BaseSession> = Arc::new(session.inner().clone());
        match advanced
            .on_invoke(
                json!({INPUTS_KEY: {}, CONFIG_KEY: incoming.unwrap_or(Value::Null)}),
                node,
                None,
            )
            .await
        {
            Ok(output) => Ok(output),
            // Python `except GraphInterrupt: raise` (line 215) — an inner
            // component asking for input must suspend the whole loop, not
            // become a loop error. `invoke` can only return a `BaseError`, so
            // the signal is re-carried as the error's source
            // (`GraphError::into_base_error`) and the blanket `Executable`
            // impl lifts it back out (graph/error.rs).
            Err(err @ GraphError::Interrupt(_)) => Err(err.into_base_error()),
            // Python `except BaseError: raise` (line 217).
            Err(GraphError::Execution(inner)) => Err(inner),
            // Python `except Exception as e: … COMPONENT_LOOP_EXECUTION_ERROR`
            // (lines 218-222) — the remaining control-flow variants
            // (`Cancelled`, `RecursionLimit`), which Python's `on_invoke`
            // never raises.
            Err(other) => Err(loop_execution_error(other.to_string(), &desc)),
        }
    }

    /// Python `graph_invoker` (`loop_comp.py:224-225`).
    fn graph_invoker(&self) -> bool {
        true
    }
}

impl ComponentComposable for LoopComponent {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }

    /// Python `isinstance(workflow_comp, LoopComponent)` (`loop_comp.py:79`).
    fn as_loop_component(&self) -> Option<&LoopComponent> {
        Some(self)
    }
}

impl WorkflowComponent for LoopComponent {}

// ---- AdvancedLoopComponent (loop_comp.py:339-474) ----

/// Python `AdvancedLoopComponent` (`loop_comp.py:339`) — the inner graph
/// `START -> condition -> (body -> post_body -> condition)*` whose conditional
/// edge is the component itself ([`Selector`]).
///
/// `on_invoke` is reached straight from [`LoopComponent::invoke`], so — unlike
/// the other components — this one implements [`Executable`] **directly**
/// (Python's `AdvancedLoopComponent` extends `Executable`, not
/// `ComponentExecutable`).
pub struct AdvancedLoopComponent {
    /// Python `self._node_id` (`loop_comp.py:347`) — the outer loop node's id,
    /// learned in [`Executable::on_invoke`].
    node_id: Mutex<Option<String>>,
    /// Python `self._body` (`loop_comp.py:348`) — the [`LoopGroup`] the graph
    /// runs as its `body` node.
    body: Arc<LoopGroup>,
    /// Python `self._post_body` (`loop_comp.py:349`) — the round counter,
    /// shared with the `post_body` graph node.
    post_body: Arc<PostLoopBody>,
    /// Python `self._condition` (`loop_comp.py:351-359`). The
    /// `None`/`Callable`/`str` dispatch of Python's `__init__` is hoisted to
    /// [`LoopComponent::build_condition`], which is the only caller.
    condition: Arc<dyn Condition>,
    /// Python `self._callbacks` (`loop_comp.py:365-368`).
    callbacks: Mutex<Vec<Arc<dyn LoopCallback>>>,
    /// Python `self._graph` (`loop_comp.py:370`) — behind a [`Mutex`] because
    /// [`Executable::on_invoke`] compiles it (`&mut self`) from `&self`.
    graph: Mutex<PregelGraph>,
    /// Python `self._in_loop` (`loop_comp.py:379`).
    in_loop: Vec<String>,
    /// Python `self._out_loop` (`loop_comp.py:380`).
    out_loop: Vec<String>,
    /// Python `self._node_session` (`loop_comp.py:381`) — built in
    /// [`Executable::on_invoke`], read by the router and the break channel.
    node_session: Mutex<Option<Arc<dyn BaseSession>>>,
}

impl AdvancedLoopComponent {
    /// Python `__init__` (`loop_comp.py:341-381`), in three phases because
    /// Rust cannot hand out `Arc<Self>` from a constructor: build the graph,
    /// publish the `Arc`, then wire the two back-references (the break nodes'
    /// controller slot and the conditional edge's router).
    pub fn new(
        body: Arc<LoopGroup>,
        condition: Arc<dyn Condition>,
        break_nodes: Vec<LoopBreakComponent>,
        callbacks: Vec<Arc<dyn LoopCallback>>,
    ) -> Result<Arc<Self>, BaseError> {
        let post_body = Arc::new(PostLoopBody::new());
        let mut graph = PregelGraph::new();
        let body_node: Arc<dyn Executable> = body.clone();
        graph.add_node(BODY_NODE_ID, body_node, false)?;
        let condition_node: Arc<dyn Executable> = Arc::new(EmptyExecutable);
        graph.add_node(CONDITION_NODE_ID, condition_node, false)?;
        let post_body_node: Arc<dyn Executable> = post_body.clone();
        graph.add_node(POST_BODY_NODE_ID, post_body_node, false)?;
        // Python lines 374-377: `START -> condition`, `body -> post_body ->
        // condition`.
        graph.add_edge(EdgeSource::Single(START.to_string()), CONDITION_NODE_ID)?;
        graph.add_edge(
            EdgeSource::Single(BODY_NODE_ID.to_string()),
            POST_BODY_NODE_ID,
        )?;
        graph.add_edge(
            EdgeSource::Single(POST_BODY_NODE_ID.to_string()),
            CONDITION_NODE_ID,
        )?;

        let component = Arc::new(Self {
            node_id: Mutex::new(None),
            body,
            post_body,
            condition,
            callbacks: Mutex::new(callbacks),
            graph: Mutex::new(graph),
            in_loop: vec![BODY_NODE_ID.to_string()],
            out_loop: vec![END.to_string()],
            node_session: Mutex::new(None),
        });

        // Python `break_node.set_controller(self)` (`loop_comp.py:360-362`).
        for break_node in break_nodes {
            break_node.set_controller(component.clone());
        }
        // Python `self._graph.add_conditional_edges(CONDITION_NODE_ID, self)`
        // (line 378). Python's cycle (`self` -> graph -> router -> `self`) is
        // reclaimed by the GC; Rust installs a weak-owning shim
        // ([`LoopConditionSelector`]) so the graph never owns the component.
        let router: Router = Arc::new(LoopConditionSelector {
            owner: Arc::downgrade(&component),
        });
        component
            .graph
            .lock()
            .expect("advanced loop graph lock")
            .add_conditional_edges(CONDITION_NODE_ID, router)?;
        Ok(component)
    }

    /// Python `register_callback` (`loop_comp.py:383-384`).
    pub fn register_callback(&self, callback: Arc<dyn LoopCallback>) {
        self.callbacks
            .lock()
            .expect("loop callbacks lock")
            .push(callback);
    }

    /// Python's `body` property (`loop_comp.py:472-474`).
    pub fn body(&self) -> &Arc<LoopGroup> {
        &self.body
    }

    /// Python's `self._condition`.
    pub fn condition(&self) -> &Arc<dyn Condition> {
        &self.condition
    }

    /// The node session [`Executable::on_invoke`] built, if it ran.
    pub fn node_session(&self) -> Option<Arc<dyn BaseSession>> {
        self.node_session
            .lock()
            .expect("loop node session lock")
            .clone()
    }

    /// Python `is_broken` (`loop_comp.py:435-439`) — a non-bool `_broken`
    /// reads as `false`.
    pub fn is_broken(&self) -> bool {
        let Some(session) = self.node_session() else {
            // Python would `AttributeError` on a `None` `_node_session`; the
            // port reads "no session" as "not broken" (no-panic divergence).
            return false;
        };
        matches!(session.state().get(&json!(BROKEN)), Some(Value::Bool(true)))
    }

    /// Python `break_loop` (`loop_comp.py:441-442`).
    pub fn break_loop(&self) {
        if let Some(session) = self.node_session() {
            let mut update = Map::new();
            update.insert(BROKEN.to_string(), json!(true));
            let _ = session.state().update(update);
        }
    }

    /// Python `_condition_invoke` (`loop_comp.py:394-433`) — the round engine:
    /// initialize/advance the index, consult the condition (short-circuited by
    /// a break), fire the four callback stages, and on exit reset the counter
    /// and clear the `post_body` outputs.
    ///
    /// Returns the selected branch: `["body"]` to loop again, `["__end__"]` to
    /// leave.
    fn condition_invoke(&self, session: &Arc<dyn BaseSession>) -> Result<Vec<String>, BaseError> {
        // Python `index = session.state().get(INDEX)` + `if index is None`
        // (lines 395-401). The key is written only by this function (0, i+1 or
        // an explicit null), so a missing/null value is the only way in; a
        // present non-integer would `TypeError` upstream and is read as 0 here
        // (no-panic divergence).
        let stored = session
            .state()
            .get(&json!(INDEX))
            .filter(|value| !value.is_null());
        let index = match stored {
            Some(value) => value.as_i64().unwrap_or(0),
            None => {
                let mut update = Map::new();
                update.insert(BROKEN.to_string(), json!(false));
                update.insert(INDEX.to_string(), json!(0));
                session.state().update(update)?;
                session.state().set_outputs(json!({INDEX: 0}));
                session.state().commit();
                0
            }
        };

        // Python lines 402-406: a checkpoint-restored counter that no longer
        // lines up with the index restarts the round.
        let mut finish_index = self.post_body.get_finish_index();
        if finish_index + 1 < index || finish_index > index {
            finish_index = index - 1;
        }

        if finish_index == index {
            let mut update = Map::new();
            update.insert(INDEX.to_string(), json!(index + 1));
            session.state().update(update)?;
            session.state().set_outputs(json!({INDEX: index + 1}));
            session.state().commit();
        }

        // Python line 408: a broken loop skips the condition entirely.
        let continue_loop = if self.is_broken() {
            false
        } else {
            self.condition.call(session.clone())?
        };

        // Python lines 409-416: `first_in_loop` XOR `end_round`, then
        // `start_round` XOR `out_loop`.
        let callbacks = self.callbacks.lock().expect("loop callbacks lock").clone();
        for callback in &callbacks {
            if finish_index < 0 {
                callback.call(LoopStage::FirstLoop, session.clone(), None)?;
            } else if finish_index == index {
                callback.call(LoopStage::EndRound, session.clone(), Some(index + 1))?;
            }
            if continue_loop {
                callback.call(LoopStage::StartRound, session.clone(), None)?;
            } else {
                callback.call(LoopStage::OutLoop, session.clone(), None)?;
            }
        }

        if !continue_loop {
            // Python lines 418-424: reset the round counter, drop the
            // `post_body` outputs on the parent session, and null the index.
            let mut update = Map::new();
            update.insert(INDEX.to_string(), Value::Null);
            update.insert(BROKEN.to_string(), json!(false));
            session.state().update(update)?;
            self.post_body.set_finish_index(-1);
            if let Some(parent) = session.parent() {
                let mut parent_update = Map::new();
                parent_update.insert(POST_BODY_NODE_ID.to_string(), Value::Null);
                parent.state().update(parent_update)?;
            }
            session.state().set_outputs(json!({INDEX: Value::Null}));
        }

        Ok(if continue_loop {
            self.in_loop.clone()
        } else {
            self.out_loop.clone()
        })
    }

    /// Python `atomic_invoke(session=self._node_session)`
    /// (`loop_comp.py:386-393` + `atomic_node.py:17-31`): validate the stored
    /// session, run the round engine, then commit the component state.
    fn atomic_invoke(&self) -> Result<Vec<String>, BaseError> {
        let session = self.node_session().ok_or_else(|| {
            // Python `_validate_session_and_state(None)` → the
            // `GRAPH_STATE_COMMIT_ERROR` "session is None" arm.
            build_error_with_kv(
                StatusCode::GraphStateCommitError,
                "",
                &[("reason", json!("session is None"))],
            )
        })?;
        // Python `_atomic_invoke` wraps every non-`BaseError` into
        // `COMPONENT_LOOP_CONDITION_EXECUTION_ERROR` (lines 387-393); Rust's
        // inner paths already return `BaseError`, so only the `None` session
        // above is the wrap-worthy case.
        let result = self.condition_invoke(&session)?;
        session.state().commit_cmp();
        Ok(result)
    }
}

impl LoopController for AdvancedLoopComponent {
    fn break_loop(&self) {
        AdvancedLoopComponent::break_loop(self);
    }

    fn is_broken(&self) -> bool {
        AdvancedLoopComponent::is_broken(self)
    }
}

/// The router Python installs as `self` (`loop_comp.py:378`). A `Weak` owner
/// breaks the `component -> graph -> router -> component` cycle the Python GC
/// would reclaim; the component outlives its graph's execution because
/// [`LoopComponent::invoke`] holds the `Arc` across the `await`.
struct LoopConditionSelector {
    owner: std::sync::Weak<AdvancedLoopComponent>,
}

#[async_trait]
impl Selector for LoopConditionSelector {
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        let owner = self.owner.upgrade().ok_or_else(|| {
            build_error_with_kv(
                StatusCode::ComponentLoopConditionExecutionError,
                "",
                &[("reason", json!("loop component dropped while routing"))],
            )
        })?;
        owner.atomic_invoke()
    }
}

#[async_trait]
impl Executable for AdvancedLoopComponent {
    /// Python `on_invoke` (`loop_comp.py:444-466`): publish the loop id, purge
    /// this node's stale io entry, compile the inner graph and run it.
    async fn on_invoke(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        let node_id = session.node_id().unwrap_or("").to_string();
        *self.node_id.lock().expect("loop node id lock") = Some(node_id.clone());
        // Python `NodeSession(loop_session, self._node_id)` (line 446).
        let node_session: Arc<dyn BaseSession> =
            Arc::new(NodeSession::new(session.clone(), &node_id, None, false));
        *self.node_session.lock().expect("loop node session lock") = Some(node_session.clone());

        // Python line 448: `set_outputs({LOOP_ID: node_id})` is buffered, so
        // the `get_state()` snapshot below does NOT see it (the snapshot reads
        // the committed partition).
        session.state().set_outputs(json!({LOOP_ID: node_id}));
        // Python lines 449-453: snapshot the io partition, narrow to
        // `parent_id` when the loop node is nested, drop this node's key, then
        // write the purged map back as this node's outputs.
        if let Some(io_state) = session.state().io_state() {
            let mut snapshot = Value::Object(io_state.get_state());
            let parent_id = session.parent_id();
            if !parent_id.is_empty() {
                snapshot = snapshot.get(parent_id).cloned().unwrap_or(Value::Null);
            }
            if is_truthy(&snapshot) {
                if let Value::Object(ref mut map) = snapshot {
                    map.remove(&node_id);
                }
            }
            session.state().set_outputs(snapshot);
        }
        session.state().commit();

        // Python lines 455-456: register the span manager when tracing is on.
        if session.tracer().is_some() {
            register_workflow_span_manager(&BaseTraceAdapter::new(session.as_ref()));
        }

        // Python lines 457-459: compile is per-invocation (the graph carries
        // the router, so it can never be cached across runs).
        //
        // No actor manager is passed (β inversion, design doc §5.3): this
        // component receives only `Arc<dyn BaseSession>`, and the session
        // keeps the narrow lifecycle port, so the outer workflow's manager is
        // not reachable from here — Python's vertices would have read it off
        // the session and never call it: the three inner nodes (`body` /
        // `condition` / `post_body`) are registered on a bare `PregelGraph`
        // with no node spec in this session, so `Vertex::init` falls back to
        // `ComponentAbility::Invoke` and no vertex here reaches a stream path.
        let compiled = {
            let mut graph = self.graph.lock().expect("advanced loop graph lock");
            graph
                .compile(session.clone(), ctx.cloned(), None)
                .map_err(GraphError::from)?
        };
        compiled.invoke(inputs, session.clone()).await?;

        // Python lines 460-463: read this node's outputs back through the
        // parent-scoped prefix, then null the io entry so a second loop over
        // the same node starts clean.
        let result = node_session
            .state()
            .get_outputs(Some(&node_id))
            .unwrap_or(Value::Null);
        if let Some(io_state) = session.state().io_state() {
            let mut update = Map::new();
            update.insert(node_id.clone(), Value::Null);
            let _ = io_state.update_by_id(&node_id, update);
        }
        Ok(result)
    }

    /// Python `graph_invoker` (`loop_comp.py:468-469`).
    fn graph_invoker(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::internal::WorkflowSession;
    use crate::workflow::components::condition::testing::{mock_session, mock_session_with_node};
    use crate::workflow::components::flow::{End, Start};
    use crate::workflow::workflow::Workflow;

    // ---- LoopType / LoopInput ----

    #[test]
    fn loop_type_values_match_python() {
        // `loop_comp.py:477-481`.
        assert_eq!(LoopType::Array.as_str(), "array");
        assert_eq!(LoopType::Number.as_str(), "number");
        assert_eq!(LoopType::AlwaysTrue.as_str(), "always_true");
        assert_eq!(LoopType::Expression.as_str(), "expression");
    }

    #[test]
    fn loop_input_model_validate_accepts_the_test_payloads() {
        // `test_loop_comp.py:35` (`number` + 1001) and `:115-117`
        // (`number` + `intermediate_var`).
        let exceed = LoopInput::from_value(&json!({"loop_type": "number", "loop_number": 1001}))
            .expect("validate");
        assert!(exceed.loop_type_is(LoopType::Number));
        assert_eq!(exceed.loop_number, Some(1001));

        let with_var = LoopInput::from_value(&json!({
            "loop_type": "number",
            "loop_number": 12,
            "intermediate_var": {"user_num": "${start.input_num}"},
        }))
        .expect("validate");
        assert_eq!(with_var.loop_number, Some(12));
        assert_eq!(
            with_var.intermediate_var,
            json!({"user_num": "${start.input_num}"})
        );
        // defaults preserved for unlisted keys (pydantic default_factory)
        assert_eq!(with_var.loop_array, json!({}));
        assert_eq!(with_var.bool_expression, json!(""));

        // `test_workflow.py`'s array form.
        let array = LoopInput::from_value(&json!({
            "loop_type": "array",
            "loop_array": {"item": "${a.array}"},
        }))
        .expect("validate");
        assert!(array.loop_type_is(LoopType::Array));
        assert_eq!(array.loop_array, json!({"item": "${a.array}"}));
        // `loop_number: Optional[int] = Field(0)` — the default is 0, NOT None.
        assert_eq!(array.loop_number, Some(0));
    }

    #[test]
    fn loop_input_model_validate_rejects_non_objects_and_bad_fields() {
        assert_eq!(
            LoopInput::from_value(&Value::Null),
            Err(LoopInputError::NotAnObject)
        );
        assert_eq!(
            LoopInput::from_value(&json!("nope")),
            Err(LoopInputError::NotAnObject)
        );
        // A non-numeric string is pydantic's lax-mode failure.
        assert!(matches!(
            LoopInput::from_value(&json!({"loop_number": "abc"})),
            Err(LoopInputError::InvalidField {
                field: "loop_number",
                ..
            })
        ));
        assert!(matches!(
            LoopInput::from_value(&json!({"loop_type": 3})),
            Err(LoopInputError::InvalidField {
                field: "loop_type",
                ..
            })
        ));
        // The rendered reason is the only surface the caller uses
        // (`loop_comp.py:219`).
        assert!(LoopInputError::NotAnObject
            .to_string()
            .contains("valid dictionary"));
    }

    #[test]
    fn loop_input_coerces_pydantic_lax_values() {
        // str→int, float→int (integral only), bool→int.
        assert_eq!(
            LoopInput::from_value(&json!({"loop_number": "12"}))
                .expect("str int")
                .loop_number,
            Some(12)
        );
        assert_eq!(
            LoopInput::from_value(&json!({"loop_number": 12.0}))
                .expect("float int")
                .loop_number,
            Some(12)
        );
        assert_eq!(
            LoopInput::from_value(&json!({"loop_number": true}))
                .expect("bool int")
                .loop_number,
            Some(1)
        );
        // explicit null is allowed by `Optional[int]`.
        assert_eq!(
            LoopInput::from_value(&json!({"loop_number": null}))
                .expect("null int")
                .loop_number,
            None
        );
        // 12.5 has no integer coercion.
        assert!(LoopInput::from_value(&json!({"loop_number": 12.5})).is_err());
    }

    #[test]
    fn loop_input_explicit_null_loop_type_matches_nothing() {
        // `Optional[str]`: an explicit null is allowed and compares equal to
        // no enum value (`loop_comp.py:176-200`).
        let input = LoopInput::from_value(&json!({"loop_type": null})).expect("null type");
        assert_eq!(input.loop_type, None);
        for t in [
            LoopType::Array,
            LoopType::Number,
            LoopType::AlwaysTrue,
            LoopType::Expression,
        ] {
            assert!(!input.loop_type_is(t));
        }
        // Python's invalid-type message renders `None` (`loop_comp.py:200`).
        assert_eq!(input.loop_type_display(), "None");
    }

    // ---- EmptyExecutable ----

    #[tokio::test]
    async fn empty_executable_is_a_null_pass_through() {
        // `loop_comp.py:309-313`.
        let (session, _state) = mock_session();
        let out = EmptyExecutable
            .on_invoke(json!({}), session, None)
            .await
            .expect("on_invoke");
        assert_eq!(out, Value::Null);
        assert!(EmptyExecutable.skip_trace());
    }

    // ---- PostLoopBody ----

    #[tokio::test]
    async fn post_loop_body_advances_and_persists_the_round_counter() {
        // `loop_comp.py:320-327`: no FINISH_INDEX in the state yet → the
        // counter goes -1 → 0 and the state is written + committed; the next
        // round goes 0 → 1.
        let (session, state) = mock_session();
        state.set_get_return(Value::Null); // line 322: `get` misses
        let body = PostLoopBody::new();
        assert_eq!(body.get_finish_index(), -1);
        body.on_invoke(json!({}), session.clone(), None)
            .await
            .expect("first round");
        assert_eq!(body.get_finish_index(), 0);
        assert_eq!(state.get_calls(), vec![json!(FINISH_INDEX)]);
        let mut expected = Map::new();
        expected.insert(FINISH_INDEX.to_string(), json!(0));
        assert_eq!(state.update_calls(), vec![expected], "line 325 write");
        assert_eq!(state.commit_calls(), 1, "line 326 commit");
        body.on_invoke(json!({}), session, None)
            .await
            .expect("second round");
        assert_eq!(body.get_finish_index(), 1);
        assert!(body.skip_trace());
    }

    #[tokio::test]
    async fn post_loop_body_resumes_from_a_checkpointed_index() {
        // `loop_comp.py:321-323`: a `finish_index` already in the state wins
        // over the in-memory counter (the resume-from-checkpoint path the
        // advanced loop component checks at `loop_comp.py:411-413`).
        let (session, state) = mock_session();
        state.set_get_return(json!(4));
        let body = PostLoopBody::new();
        body.on_invoke(json!({}), session, None)
            .await
            .expect("resume");
        assert_eq!(body.get_finish_index(), 5);
        let mut expected = Map::new();
        expected.insert(FINISH_INDEX.to_string(), json!(5));
        assert_eq!(state.update_calls(), vec![expected]);
        assert_eq!(state.commit_calls(), 1);
    }

    #[test]
    fn post_loop_body_set_finish_index_is_the_reset_path() {
        // `loop_comp.py:433` — the exit path resets the counter to -1.
        let body = PostLoopBody::new();
        body.set_finish_index(9);
        assert_eq!(body.get_finish_index(), 9);
        body.set_finish_index(-1);
        assert_eq!(body.get_finish_index(), -1);
    }

    // ---- LoopBreakComponent ----

    struct FlagController {
        broken: std::sync::atomic::AtomicBool,
    }

    impl LoopController for FlagController {
        fn break_loop(&self) {
            self.broken.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        fn is_broken(&self) -> bool {
            self.broken.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    #[tokio::test]
    async fn loop_break_component_flips_the_controller_and_returns_empty() {
        // `loop_comp.py:248-256`.
        let controller = Arc::new(FlagController {
            broken: std::sync::atomic::AtomicBool::new(false),
        });
        let component = LoopBreakComponent::new();
        component.set_controller(controller.clone());
        let (session, _state) = mock_session_with_node("break_1");
        let api = NodeSessionApi::with_session(NodeSession::with_id(session, "break_1"));
        let out = component
            .invoke(json!({}), api, None)
            .await
            .expect("invoke");
        assert_eq!(out, json!({}));
        assert!(controller.is_broken());
        assert!(component.controller().is_some());
    }

    #[tokio::test]
    async fn loop_break_component_without_a_controller_is_a_typed_error() {
        // `loop_comp.py:249-254`.
        let component = LoopBreakComponent::new();
        let (session, _state) = mock_session_with_node("break_1");
        let api = NodeSessionApi::with_session(NodeSession::with_id(session, "break_1"));
        let err = component
            .invoke(json!({}), api, None)
            .await
            .expect_err("no controller");
        assert_eq!(err.status(), StatusCode::ComponentLoopBreakExecutionError);
        assert!(err
            .to_string()
            .contains("failed to initialize loop controller"));
    }

    #[test]
    fn loop_break_component_clones_share_the_controller_slot() {
        // Divergence note: `to_executable`/`Clone` must not fork the slot, or
        // the graph's copy would never see the controller set on the builder's
        // copy (`loop_comp.py:360-362` sets it once, before the graph runs).
        let original = LoopBreakComponent::new();
        let clone = original.clone();
        clone.set_controller(Arc::new(FlagController {
            broken: std::sync::atomic::AtomicBool::new(false),
        }));
        assert!(original.controller().is_some());
        // The probe hands the group the same shared slot.
        let probe: &dyn ComponentComposable = &original;
        assert!(probe.as_loop_break_component().is_some());
    }

    // ---- LoopSetVariableComponent ----

    #[test]
    fn set_variable_rejects_an_empty_mapping() {
        // `loop_comp.py:263-267`.
        let err = LoopSetVariableComponent::new(Map::new()).expect_err("empty mapping");
        assert_eq!(err.status(), StatusCode::ComponentLoopSetVarParamInvalid);
        assert!(err
            .to_string()
            .contains("variable_mapping is None or empty"));
    }

    #[test]
    fn generate_output_nests_keys_outermost_first() {
        // `loop_comp.py:298-305` — the loop is built from the innermost key
        // outwards.
        assert_eq!(
            LoopSetVariableComponent::generate_output(&[], json!(1)),
            json!(1)
        );
        assert_eq!(
            LoopSetVariableComponent::generate_output(&["a"], json!(1)),
            json!({"a": 1})
        );
        assert_eq!(
            LoopSetVariableComponent::generate_output(&["a", "b"], json!(1)),
            json!({"a": {"b": 1}})
        );
        assert_eq!(
            LoopSetVariableComponent::generate_output(&["a", "b", "c"], json!(1)),
            json!({"a": {"b": {"c": 1}}})
        );
    }

    #[test]
    fn generate_value_resolves_references_from_the_global_state() {
        // `loop_comp.py:291-296`.
        let (session, state) = mock_session_with_node("loop_3");
        state.set_global("loop_2.result", json!(117));
        let api = NodeSessionApi::with_session(NodeSession::with_id(session, "loop_3"));
        assert_eq!(
            LoopSetVariableComponent::generate_value(&api, &json!("${loop_2.result}")),
            json!(117)
        );
        // A literal string passes through untouched.
        assert_eq!(
            LoopSetVariableComponent::generate_value(&api, &json!("plain")),
            json!("plain")
        );
        // A non-string passes through untouched.
        assert_eq!(
            LoopSetVariableComponent::generate_value(&api, &json!({"k": 1})),
            json!({"k": 1})
        );
        // An unresolvable reference is null (Python's `None`).
        assert_eq!(
            LoopSetVariableComponent::generate_value(&api, &json!("${missing.key}")),
            Value::Null
        );
        assert_eq!(
            state.get_global_calls(),
            vec![json!("loop_2.result"), json!("missing.key")]
        );
    }

    #[tokio::test]
    async fn set_variable_writes_into_the_target_node_outputs() {
        // `loop_comp.py:270-289` — `LoopSetVariableComponent({"${loop.user_num}":
        // "${loop_2.result}"})` sets node `loop`'s outputs to
        // `{"user_num": 117}` (this is what puts `user_num` into
        // `test_loop_comp.py`'s `end_out`).
        let mapping: Map<String, Value> = serde_json::from_value(json!({
            "${loop.user_num}": "${loop_2.result}"
        }))
        .expect("mapping");
        let component = LoopSetVariableComponent::new(mapping).expect("component");

        let (root, root_state) = mock_session_with_node("l");
        root_state.set_global("loop_2.result", json!(117));
        // The component runs as the `loop_3` node: `session.inner().parent()`
        // is the workflow session the target node is hung off (here the mock
        // standing in for it is `root` itself).
        let api = NodeSessionApi::with_session(NodeSession::with_id(root, "loop_3"));

        let out = component
            .invoke(json!({}), api, None)
            .await
            .expect("invoke");
        assert_eq!(out, Value::Null);
        // The fresh `NodeSession(root_session, "loop")` writes the nested
        // output into that session's shared state.
        assert_eq!(root_state.get_global_calls(), vec![json!("loop_2.result")]);
        assert_eq!(
            root_state.set_outputs_calls(),
            vec![json!({"user_num": 117})]
        );
    }

    // ===== orchestration half: module constants (`loop_comp.py:33-38`) =====

    #[test]
    fn loop_module_constants_match_python() {
        assert_eq!(BROKEN, "_broken");
        assert_eq!(FIRST_IN_LOOP, "_first_in_loop");
        assert_eq!(CONDITION_NODE_ID, "condition");
        assert_eq!(BODY_NODE_ID, "body");
        assert_eq!(POST_BODY_NODE_ID, "post_body");
        assert_eq!(FINISHED_STREAM_NODES, "finished_stream_nodes");
    }

    // ===== orchestration half: local helpers =====

    #[test]
    fn json_type_name_matches_python_type_names() {
        // `type(x).__name__` (`loop_comp.py:172`).
        assert_eq!(json_type_name(&Value::Null), "NoneType");
        assert_eq!(json_type_name(&json!(true)), "bool");
        assert_eq!(json_type_name(&json!(1)), "int");
        assert_eq!(json_type_name(&json!(1.5)), "float");
        assert_eq!(json_type_name(&json!("s")), "string");
        assert_eq!(json_type_name(&json!([])), "list");
        assert_eq!(json_type_name(&json!({})), "dict");
    }

    #[test]
    fn coerce_int_matches_python_int_semantics() {
        // `int(x)` with a `(TypeError, ValueError)` fallback (`loop_comp.py:179-181`).
        assert_eq!(coerce_int_or(&json!(12), 1000), 12);
        assert_eq!(coerce_int_or(&json!(true), 1000), 1);
        assert_eq!(coerce_int_or(&json!(false), 1000), 0);
        // A float truncates toward zero.
        assert_eq!(coerce_int_or(&json!(12.9), 1000), 12);
        assert_eq!(coerce_int_or(&json!(-12.9), 1000), -12);
        assert_eq!(coerce_int_or(&json!(" 12 "), 1000), 12);
        // `ValueError` / `TypeError` arms fall back to the default.
        assert_eq!(coerce_int_or(&json!("abc"), 1000), 1000);
        assert_eq!(coerce_int_or(&Value::Null, 1000), 1000);
        assert_eq!(coerce_int_or(&json!({}), 1000), 1000);
    }

    // ===== orchestration half: LoopGroup (`loop_comp.py:41-167`) =====

    #[test]
    fn loop_group_check_validate_reports_the_three_reasons() {
        // `loop_comp.py:136-147` — order matters: start nodes, end nodes, then
        // the empty graph.
        let mut group = LoopGroup::new();
        let err = group.check_validate().expect_err("start nodes missing");
        assert_eq!(
            err.code(),
            StatusCode::ComponentLoopGroupParamInvalid.code()
        );
        assert!(err
            .to_string()
            .contains("missing start_nodes in loop group"));

        group.start_nodes(["n1".to_string()]).expect("start nodes");
        let err = group.check_validate().expect_err("end nodes missing");
        assert!(err.to_string().contains("missing end_nodes in loop group"));

        group.end_nodes(["n1".to_string()]).expect("end nodes");
        let err = group.check_validate().expect_err("empty graph");
        assert!(err.to_string().contains("loop group is empty"));
    }

    #[test]
    fn loop_group_start_and_end_bookkeeping() {
        // `start_comp`/`end_comp` append (and de-duplicate); `start_nodes`/
        // `end_nodes` replace the whole list (`loop_comp.py:74-103`).
        let mut group = LoopGroup::new();
        group.start_comp("a").expect("start a");
        group.start_comp("a").expect("start a again");
        group.end_comp("b").expect("end b");
        assert_eq!(group.loop_start_nodes(), ["a".to_string()]);
        assert_eq!(group.loop_end_nodes(), ["b".to_string()]);

        group.start_nodes(["c", "d"]).expect("start nodes");
        group.end_nodes(["e"]).expect("end nodes");
        assert_eq!(group.loop_start_nodes(), ["c".to_string(), "d".to_string()]);
        assert_eq!(group.loop_end_nodes(), ["e".to_string()]);
    }

    #[test]
    fn loop_group_collects_break_components_and_node_ids() {
        // `loop_comp.py:66-72` — the `LoopBreakComponent` probe plus the
        // insertion-ordered id list.
        let mut group = LoopGroup::new();
        let break_comp = LoopBreakComponent::new();
        group
            .add_workflow_comp("loop_1", &AddTenNode, AddWorkflowCompArgs::default())
            .expect("add loop_1");
        group
            .add_workflow_comp("brk", &break_comp, AddWorkflowCompArgs::default())
            .expect("add brk");
        assert_eq!(group.node_ids(), ["loop_1".to_string(), "brk".to_string()]);
        assert_eq!(group.break_components().len(), 1);
    }

    #[test]
    fn loop_group_rejects_a_nested_loop_component() {
        // `loop_comp.py:58-63`.
        let mut outer = LoopGroup::new();
        let inner = build_loop_component();
        let err = match outer.add_workflow_comp("nested", &inner, AddWorkflowCompArgs::default()) {
            Ok(_) => panic!("a nested LoopComponent must be rejected"),
            Err(err) => err,
        };
        assert_eq!(
            err.code(),
            StatusCode::ComponentLoopGroupParamInvalid.code()
        );
        assert!(err
            .to_string()
            .contains("cannot add 'LoopComponent' to a loop group."));
    }

    // ===== oracle: `tests/.../mock_nodes.py:287-305` =====

    /// Python `AddTenNode` (`mock_nodes.py:287-305`) — a `WorkflowComponent`
    /// whose `invoke` returns `{"result": inputs["source"] + 10}`. The Python
    /// class also carries an ignored `check_map` and a `generate_value`
    /// staticmethod; neither is reachable from `test_loop_comp.py`.
    struct AddTenNode;

    #[async_trait]
    impl ComponentExecutable for AddTenNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let source = inputs.get("source").and_then(Value::as_i64).unwrap_or(0);
            Ok(json!({ "result": source + 10 }))
        }
    }

    impl ComponentComposable for AddTenNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(AddTenNode)
        }
    }

    impl WorkflowComponent for AddTenNode {}

    /// The `loop_group` both `test_loop_comp.py` cases share in spirit: one
    /// `AddTenNode` driven by `${loop.index}`, valid enough for
    /// `LoopComponent::new`'s eager `check_validate`.
    fn build_loop_component() -> LoopComponent {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "loop_1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${loop.index}"})),
                    ..Default::default()
                },
            )
            .expect("add loop_1");
        group.start_nodes(["loop_1"]).expect("start nodes");
        group.end_nodes(["loop_1"]).expect("end nodes");
        LoopComponent::new(Arc::new(group), json!({"l_out": "${loop_1.result}"}))
            .expect("loop component")
    }

    fn new_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    // ===== e2e: `test_loop_comp.py::test_loop_number_exceeds_max_limit` =====

    #[tokio::test]
    async fn test_loop_number_exceeds_max_limit() {
        // `test_loop_comp.py:23-44` — `loop_number: 1001` trips the default
        // `LOOP_NUMBER_MAX_LIMIT_DEFAULT` (1000) before any round runs.
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"input_num": "${num}"})),
            None,
            None,
        )
        .expect("set start");
        let end = End::new(None).expect("no conf");
        flow.set_end_comp(
            "end",
            &end,
            Some(json!({"end_out": "${loop}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");

        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "loop_1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${loop.index}"})),
                    ..Default::default()
                },
            )
            .expect("add loop_1");
        group.start_nodes(["loop_1"]).expect("start nodes");
        group.end_nodes(["loop_1"]).expect("end nodes");

        let loop_component =
            LoopComponent::new(Arc::new(group), json!({"l_out": "${loop_1.result}"}))
                .expect("loop component");
        flow.add_workflow_comp(
            "loop",
            &loop_component,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"loop_type": "number", "loop_number": 1001})),
                ..Default::default()
            },
        )
        .expect("add loop");

        flow.add_connection(EdgeSource::Single("start".into()), "loop")
            .expect("start -> loop");
        flow.add_connection(EdgeSource::Single("loop".into()), "end")
            .expect("loop -> end");

        let err = flow
            .invoke(json!({"num": 0}), new_session(), None)
            .await
            .expect_err("loop_number 1001 exceeds the default limit");
        assert_eq!(err.code(), StatusCode::ComponentLoopExecutionError.code());
        assert!(err.to_string().contains("exceeds maximum limit"));
    }

    // ===== e2e: `test_loop_comp.py::test_loop_number` =====

    #[tokio::test]
    async fn test_loop_number() {
        // `test_loop_comp.py:95-127`. Twelve rounds of `index + 10` /
        // `user_num + 10`, with `loop_3` republishing `loop_2.result` as the
        // loop node's `user_num`.
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"input_arr": "${array}", "input_num": "${num}"})),
            None,
            None,
        )
        .expect("set start");
        let end = End::new(None).expect("no conf");
        flow.set_end_comp(
            "end",
            &end,
            Some(json!({"end_out": "${loop}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");

        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "loop_1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${loop.index}"})),
                    ..Default::default()
                },
            )
            .expect("add loop_1");
        group
            .add_workflow_comp(
                "loop_2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${loop.user_num}"})),
                    ..Default::default()
                },
            )
            .expect("add loop_2");
        let set_variable = LoopSetVariableComponent::new(
            serde_json::from_value(json!({"${loop.user_num}": "${loop_2.result}"}))
                .expect("mapping"),
        )
        .expect("set variable");
        group
            .add_workflow_comp("loop_3", &set_variable, AddWorkflowCompArgs::default())
            .expect("add loop_3");
        group.start_nodes(["loop_1"]).expect("start nodes");
        group.end_nodes(["loop_3"]).expect("end nodes");
        group
            .add_connection(EdgeSource::Single("loop_1".into()), "loop_2")
            .expect("loop_1 -> loop_2");
        group
            .add_connection(EdgeSource::Single("loop_2".into()), "loop_3")
            .expect("loop_2 -> loop_3");

        let loop_component = LoopComponent::new(
            Arc::new(group),
            json!({"l_out1": "${loop_1.result}", "l_out2": "${loop_2.result}"}),
        )
        .expect("loop component");
        flow.add_workflow_comp(
            "loop",
            &loop_component,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "loop_type": "number",
                    "loop_number": 12,
                    "intermediate_var": {"user_num": "${start.input_num}"},
                })),
                ..Default::default()
            },
        )
        .expect("add loop");

        flow.add_connection(EdgeSource::Single("start".into()), "loop")
            .expect("start -> loop");
        flow.add_connection(EdgeSource::Single("loop".into()), "end")
            .expect("loop -> end");

        let results = flow
            .invoke(json!({"array": [4, 5, 6], "num": -3}), new_session(), None)
            .await
            .expect("invoke");
        assert_eq!(
            results.result,
            json!({"output": {"end_out": {
                "user_num": 117,
                "l_out1": [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21],
                "l_out2": [7, 17, 27, 37, 47, 57, 67, 77, 87, 97, 107, 117],
            }}})
        );
    }
}
