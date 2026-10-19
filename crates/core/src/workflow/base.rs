//! Workflow base types — Rust port of `openjiuwen/core/workflow/base.py` (v0.1.19).
//!
//! Covers the card (metadata), the chunk/state vocabulary the run surface
//! speaks, the output container, and the workflow cache-key helper.
//!
//! # Divergences from Python
//!
//! - `WorkflowCard.input_params: Optional[dict[str, Any] | Type[BaseModel]]`:
//!   the `Type[BaseModel]` alternative needs reflection and is dropped — Rust
//!   carries the dict (JSON) form only. Non-dict JSON values are not rejected
//!   (pydantic would); the value passes through untouched.
//! - `WorkflowCard.tool_info()` mirrors Python's truthiness test
//!   (`self.input_params if self.input_params else {}`): an **empty dict** is
//!   falsy in Python, so it falls back to `{}` here too (`None` and `Null`
//!   likewise). A non-object value would be a pydantic validation error in
//!   Python; Rust passes it through.
//! - `WorkflowChunkType` is defined upstream but referenced nowhere in core —
//!   ported verbatim for surface parity.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::tools::ToolInfo;

/// Python `WORKFLOW_DRAWABLE` (base.py:12) — env-var gate that makes branch
/// routers draw themselves. Read via [`workflow_drawable_enabled`] by the
/// workflow engine (C37) exactly like `_workflow.py:153`.
pub const WORKFLOW_DRAWABLE: &str = "WORKFLOW_DRAWABLE";

/// Python `os.environ.get(WORKFLOW_DRAWABLE, "false").lower() == "true"`.
///
/// Two construction sites read it, each once, at its own build time:
/// [`BaseWorkflow::new`](crate::workflow::engine::BaseWorkflow::new)
/// (`_workflow.py:152-156`, deciding whether the engine keeps a shadow graph at
/// all) and
/// [`BranchRouter::new`](crate::workflow::components::flow::BranchRouter::new)
/// (`branch_router.py:47-49`, deciding whether the router records its targets).
/// The default is `false`; `.lower()` is `eq_ignore_ascii_case` (no trimming —
/// Python neither trims nor accepts `"1"`).
pub fn workflow_drawable_enabled() -> bool {
    std::env::var(WORKFLOW_DRAWABLE)
        .map(|value| value.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// The lock every test that flips [`WORKFLOW_DRAWABLE`] must hold.
///
/// The variable is process-global and `cargo test` runs threads in parallel by
/// default, so the gate tests (engine hooks, router accumulation, the
/// visualizer's branch-arm labels) serialize on one mutex declared here — next
/// to the variable they share — rather than one per test module.
#[cfg(test)]
pub(crate) fn drawable_env_guard() -> std::sync::MutexGuard<'static, ()> {
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [`WORKFLOW_DRAWABLE`] pinned to a value for as long as this guard lives,
/// restored on drop (a panicking test restores it too).
///
/// The companion piece of [`drawable_env_guard`]: take the lock for the whole
/// test, then scope the flip with this.
#[cfg(test)]
pub(crate) struct DrawableEnvVar(Option<String>);

#[cfg(test)]
impl DrawableEnvVar {
    pub(crate) fn set(value: &str) -> Self {
        let previous = std::env::var(WORKFLOW_DRAWABLE).ok();
        std::env::set_var(WORKFLOW_DRAWABLE, value);
        Self(previous)
    }

    /// `WORKFLOW_DRAWABLE=true` — the gate Python's `os.environ.get(...)`.
    pub(crate) fn on() -> Self {
        Self::set("true")
    }

    /// `WORKFLOW_DRAWABLE=false` — explicitly off, so the assertion does not
    /// depend on the variable being unset.
    pub(crate) fn off() -> Self {
        Self::set("false")
    }
}

#[cfg(test)]
impl Drop for DrawableEnvVar {
    fn drop(&mut self) {
        match self.0.take() {
            Some(value) => std::env::set_var(WORKFLOW_DRAWABLE, value),
            None => std::env::remove_var(WORKFLOW_DRAWABLE),
        }
    }
}

// ---- WorkflowCard (base.py:15) ----

/// Metadata card for a workflow (Python `WorkflowCard` extends `BaseCard`).
///
/// `BaseCard` (common/schema/card.py:9) contributes `id`/`name`/
/// `description`; `id` defaults to `uuid4().hex` (32 lowercase hex chars, no
/// dashes — `.simple()` keeps parity with Python's `.hex`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkflowCard {
    #[serde(default = "default_card_id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    /// Input schema: a JSON object of parameter definitions (Python also
    /// accepts a pydantic model *class* — not representable, see module doc).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_params: Option<Value>,
}

fn default_card_id() -> String {
    Uuid::new_v4().simple().to_string()
}

impl Default for WorkflowCard {
    fn default() -> Self {
        Self {
            id: default_card_id(),
            name: String::new(),
            description: String::new(),
            version: String::new(),
            input_params: None,
        }
    }
}

impl WorkflowCard {
    /// Python `WorkflowCard.tool_info` (base.py:24): the card flattened into a
    /// tool definition. An empty-dict `input_params` is falsy in Python and
    /// falls back to `{}` — mirrored here (see module doc).
    pub fn tool_info(&self) -> ToolInfo {
        let parameters = match &self.input_params {
            Some(v) if is_truthy_object(v) => v.clone(),
            _ => json!({}),
        };
        ToolInfo::new(&self.name, &self.description, parameters)
    }

    /// Python `BaseCard.to_str` (card.py:24) — the trace label the workflow
    /// engine logs on every run (`workflow=...` kwarg, `_workflow.py:259`).
    pub fn to_str(&self) -> String {
        format!("id={},name={}", self.id, self.name)
    }
}

fn is_truthy_object(v: &Value) -> bool {
    v.as_object().map(|m| !m.is_empty()).unwrap_or(false)
}

/// Python truthiness for `Value` (`if results:` — an empty map/list/string and
/// a zero/false/null are all falsy there).
///
/// Declared here rather than in `workflow/engine.rs` (its C28.5 home) so that
/// `workflow/components/**` can reach it without an edge to the engine — the
/// component layer sits *below* the engine (`_workflow.py`), and
/// `ExpressionCondition` needs the same test for `&&`/`||`/`not`/`bool()`
/// (`expression.py:379-383`).
pub(crate) fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

// ---- WorkflowChunkType (base.py:32) ----

/// Types of data chunks produced during workflow execution (Python
/// `WorkflowChunkType` str-enum; referenced nowhere in core — surface parity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowChunkType {
    /// Stream from user/agent interactions (`"interaction"`).
    Interaction,
    /// Stream from final output node (`"output"`).
    Output,
    /// Stream containing error information (`"error"`).
    Error,
}

// ---- WorkflowExecutionState (base.py:43) ----

/// Possible states of workflow execution (Python `WorkflowExecutionState`
/// str-enum; wire values are the SCREAMING originals).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowExecutionState {
    /// Workflow completed successfully (`"COMPLETED"`).
    #[serde(rename = "COMPLETED")]
    Completed,
    /// Workflow is waiting for user input (`"INPUT_REQUIRED"`).
    #[serde(rename = "INPUT_REQUIRED")]
    InputRequired,
    /// Workflow encountered an error (`"ERROR"`).
    #[serde(rename = "ERROR")]
    Error,
}

// ---- WorkflowChunk (base.py:55) ----

// The workflow output-chunk union (Python
// `WorkflowChunk = Union[OutputSchema, CustomSchema, TraceSchema]`) is the
// marker trait **defined in `session::stream`** (sunk 2026-10-08; previously
// declared here since C23). Its three implementors — `OutputSchema` /
// `TraceSchema` / `CustomSchema` — have always lived in that module, so the
// trait belongs there; declaring it here cost `session → workflow`, an upward
// edge. Re-exported so the `crate::workflow::WorkflowChunk` path (and the
// `workflow/mod.rs:130` facade) is unchanged.
pub use crate::session::stream::WorkflowChunk;

// ---- WorkflowOutput (base.py:58) ----

/// Final output container for workflow execution (Python `WorkflowOutput`).
///
/// `result` is "either as list of chunks or dictionary" upstream — a JSON
/// value here; `state` is the terminal execution state.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorkflowOutput {
    /// Output data, either as list of chunks or dictionary.
    pub result: Value,
    /// Final state of the workflow execution.
    pub state: WorkflowExecutionState,
}

// ---- generate_workflow_key (base.py:68) ----

/// Python `generate_workflow_key` (base.py:68): the workflow-cache key is
/// `"{workflow_id}_{workflow_version}"`.
pub fn generate_workflow_key(workflow_id: &str, workflow_version: &str) -> String {
    format!("{workflow_id}_{workflow_version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_workflow_key_joins_id_and_version() {
        // base.py:68-69.
        assert_eq!(
            generate_workflow_key("wf-123", "v2"),
            "wf-123_v2".to_string()
        );
        assert_eq!(generate_workflow_key("", ""), "_");
    }

    #[test]
    fn card_defaults_match_base_card() {
        let card = WorkflowCard::default();
        // uuid4().hex — 32 lowercase hex chars, no dashes (card.py:19).
        assert_eq!(card.id.len(), 32);
        assert!(card.id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(card.name, "");
        assert_eq!(card.description, "");
        assert_eq!(card.version, "");
        assert!(card.input_params.is_none());
    }

    #[test]
    fn card_to_str_matches_base_card_format() {
        let card = WorkflowCard {
            id: "abc".to_string(),
            name: "my-wf".to_string(),
            ..WorkflowCard::default()
        };
        // card.py:24-25: f'id={self.id},name={self.name}'.
        assert_eq!(card.to_str(), "id=abc,name=my-wf");
    }

    #[test]
    fn card_tool_info_maps_fields_with_python_truthiness() {
        // Non-empty dict → passed through.
        let card = WorkflowCard {
            name: "n".to_string(),
            description: "d".to_string(),
            input_params: Some(json!({"a": 1})),
            ..WorkflowCard::default()
        };
        let info = card.tool_info();
        assert_eq!(info.name, "n");
        assert_eq!(info.description, "d");
        assert_eq!(info.parameters, json!({"a": 1}));
        assert_eq!(info.type_, "function");

        // Empty dict is falsy in Python → falls back to {} (base.py:28).
        let empty = WorkflowCard {
            input_params: Some(json!({})),
            ..WorkflowCard::default()
        };
        assert_eq!(empty.tool_info().parameters, json!({}));

        // None → {}.
        assert_eq!(WorkflowCard::default().tool_info().parameters, json!({}));
    }

    #[test]
    fn chunk_type_wire_names_are_lowercase() {
        let v = serde_json::to_value(WorkflowChunkType::Interaction).expect("ser");
        assert_eq!(v, json!("interaction"));
        let v = serde_json::to_value(WorkflowChunkType::Output).expect("ser");
        assert_eq!(v, json!("output"));
        let v = serde_json::to_value(WorkflowChunkType::Error).expect("ser");
        assert_eq!(v, json!("error"));
        let back: WorkflowChunkType = serde_json::from_value(json!("error")).expect("de");
        assert_eq!(back, WorkflowChunkType::Error);
    }

    #[test]
    fn execution_state_wire_names_are_screaming() {
        for (state, wire) in [
            (WorkflowExecutionState::Completed, "COMPLETED"),
            (WorkflowExecutionState::InputRequired, "INPUT_REQUIRED"),
            (WorkflowExecutionState::Error, "ERROR"),
        ] {
            assert_eq!(serde_json::to_value(state).expect("ser"), json!(wire));
            let back: WorkflowExecutionState = serde_json::from_value(json!(wire)).expect("de");
            assert_eq!(back, state);
        }
    }

    #[test]
    fn workflow_output_roundtrips() {
        let out = WorkflowOutput {
            result: json!([{"chunk": 1}]),
            state: WorkflowExecutionState::InputRequired,
        };
        let v = serde_json::to_value(&out).expect("ser");
        assert_eq!(
            v,
            json!({"result": [{"chunk": 1}], "state": "INPUT_REQUIRED"})
        );
        let back: WorkflowOutput = serde_json::from_value(v).expect("de");
        assert_eq!(back, out);
    }

    #[test]
    fn card_serde_defaults_apply() {
        // A JSON card without id/name gets BaseCard's defaults.
        let card: WorkflowCard = serde_json::from_value(json!({"version": "1.0"})).expect("de");
        assert_eq!(card.id.len(), 32);
        assert_eq!(card.version, "1.0");
    }
}
