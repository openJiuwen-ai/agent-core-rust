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
//! The **orchestration** half — [`LoopGroup`], [`LoopComponent`] and
//! [`AdvancedLoopComponent`] — lands in C32.2 (see the design doc §11.7).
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
//!
//! # Divergences from Python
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

use crate::common::constants::FINISH_INDEX;
use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::Executable;
use crate::graph::GraphError;
use crate::session::internal::{BaseSession, NodeSession};
use crate::session::node_session_api::NodeSessionApi;
use crate::session::state_traits::State;
use crate::session::utils::{extract_origin_key, is_ref_path, NESTED_PATH_SPLIT};
use crate::workflow::components::component::{
    ComponentComposable, ComponentExecutable, WorkflowComponent,
};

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
                write!(f, "Input should be a valid dictionary or instance of LoopInput")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::components::condition::testing::{
        mock_session, mock_session_with_node,
    };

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
            self.broken
                .store(true, std::sync::atomic::Ordering::SeqCst);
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
        assert!(err.to_string().contains("variable_mapping is None or empty"));
    }

    #[test]
    fn generate_output_nests_keys_outermost_first() {
        // `loop_comp.py:298-305` — the loop is built from the innermost key
        // outwards.
        assert_eq!(LoopSetVariableComponent::generate_output(&[], json!(1)), json!(1));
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
        assert_eq!(state.get_global_calls(), vec![
            json!("loop_2.result"),
            json!("missing.key")
        ]);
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

        let out = component.invoke(json!({}), api, None).await.expect("invoke");
        assert_eq!(out, Value::Null);
        // The fresh `NodeSession(root_session, "loop")` writes the nested
        // output into that session's shared state.
        assert_eq!(root_state.get_global_calls(), vec![json!("loop_2.result")]);
        assert_eq!(root_state.set_outputs_calls(), vec![json!({"user_num": 117})]);
    }
}
