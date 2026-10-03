//! The `Workflow` facade (Python `workflow/workflow.py:98-327`, v0.1.19).
//!
//! `Workflow` is the **user-facing construction API**: a thin, chainable
//! wrapper around [`BaseWorkflow`] (the engine) that adds two bits of policy
//! the engine deliberately doesn't know about:
//!
//! 1. **`set_start_comp`/`set_end_comp` sugar** — fixed `wait_for_all` /
//!    ability presets so callers don't hand-roll them.
//! 2. **`response_mode` translation** (`set_end_comp`, workflow.py:248-262):
//!    `"streaming"` → `STREAM` (+`TRANSFORM` when a stream-input schema
//!    exists; bare `[STREAM]` when neither schema exists) and marks the
//!    workflow streaming; anything else → `INVOKE` (+`COLLECT` when a
//!    stream-input schema exists).
//!
//! ## Python → Rust mapping
//!
//! | Python (`workflow.py`) | Rust | Note |
//! |---|---|---|
//! | `_WorkflowMeta` (73-95) | — | **not ported** (see divergences) |
//! | `__init__` (106-117) | [`Workflow::new`]/[`Workflow::from_config`] | the `card=None` branch is `Workflow::new(WorkflowCard::default())` |
//! | `_task_group_scope` (119-129) | — | no task-group port (see divergences) |
//! | `card` property (132) | [`Workflow::card`] | |
//! | `set_start_comp` (136-167) | [`Workflow::set_start_comp`] | |
//! | `add_workflow_comp` (169-217) | [`Workflow::add_workflow_comp`] | kwargs → [`AddWorkflowCompArgs`] |
//! | `set_end_comp` (219-277) | [`Workflow::set_end_comp`] | response_mode translation |
//! | `add_connection` (279-293) | [`Workflow::add_connection`] | `str \| list[str]` → [`EdgeSource`] |
//! | `add_stream_connection` (295-309) | [`Workflow::add_stream_connection`] | |
//! | `add_conditional_connection` (311-326) | [`Workflow::add_conditional_connection`] | |
//! | `invoke` (328-416) | [`Workflow::invoke`] | execution + `WorkflowOutput` |
//! | `stream` (410-470) | [`Workflow::stream`] | async generator → callback (see divergences) |
//! | `draw` (471-500) | [`Workflow::draw`] | `output_format` dropped (see divergences) |
//! | `_stream` (501-592) | `stream_internal` | the shared execution body |
//! | `_sub_invoke`/`_sub_stream` (592-652) | [`Workflow::invoke_sub`]/[`Workflow::stream_sub`] | `is_sub` kwarg → separate methods |
//! | `_execute_with_timeout` (654-693) | `execute_with_timeout` | |
//! | `_create_workflow_session` (707-746) | `create_workflow_session`/`create_sub_workflow_session` | the `is_sub` flag splits |
//! | `_validate_inputs` (748-756) | `validate_inputs` | |
//! | `_validate_session` (758-762) | — | unreachable in Rust (see divergences) |
//!
//! ## Divergences from Python
//!
//! - **`stream` takes a callback instead of being an async generator**: the
//!   crate's stream surface is pull-based-callback
//!   ([`StreamWriterManager::stream_output`] takes `FnMut(OutputSchema)`), so
//!   `stream(inputs, session, context, stream_modes, on_chunk)` hands each
//!   chunk to `on_chunk` and returns when the workflow finishes. Python's
//!   `async for chunk in workflow.stream(...)` becomes
//!   `workflow.stream(..., |chunk| ...).await`. No chunk is lost: the
//!   `workflow_final` chunk travels through the same callback.
//! - **Background tasks are not ported**: Python runs the graph invocation in
//!   a `create_background_task(..., group="workflow")` and drains the emitter
//!   concurrently, cancelling on the way out. Rust has no task-group port
//!   (deliberate, §8.4), so the graph invocation and the emitter drain are two
//!   futures driven by `tokio::join!` on the caller's task — the emitter is
//!   still closed only after the graph half finishes, which is what makes the
//!   drain terminate. Cancellation of the join is the caller's concern
//!   (dropping the future), not a `task.cancel(reason=...)` call.
//! - **`_validate_session` is not ported**: its whole body is `if not session:
//!   raise ...`, and `Arc<dyn BaseSession>` cannot be falsy — the check is
//!   unrepresentable rather than skipped.
//! - **`skip_inputs_validate` / `is_sub` kwargs are gone**: `is_sub` became the
//!   separate [`Workflow::invoke_sub`]/[`Workflow::stream_sub`] entry points;
//!   input validation always runs (the public entry points are the
//!   validate-then-run pair). Python's `_validate_inputs` discards the
//!   `format_with_schema` projection (its `inputs =` assignment is a dead
//!   local), so only the validation half is ported.
//! - **`InteractiveInput` guard** (`_validate_inputs`): Python skips schema
//!   validation when `inputs` is an `InteractiveInput` instance. `Value` is
//!   untyped — there is no Rust analogue of that runtime class — so the guard
//!   keys off the `{user_inputs, raw_inputs}` wire shape instead
//!   ([`InteractiveInput::is_serialized_shape`]), the same stand-in the
//!   checkpointer hook's `isinstance(inputs, InteractiveInput)` gate uses
//!   (`graph.rs`). A resumed interactive payload is therefore not validated
//!   against the workflow's input schema; a plain inputs dict still is.
//! - **Session tracer inheritance**: Python's `WorkflowSession.__init__` copies
//!   `parent.tracer()` and `create_workflow_session` only builds a `Tracer`
//!   when none came down (`elif trace_id: update_trace_id`). The Rust
//!   [`WorkflowSession`] starts traceless (C19 port), so a fresh [`Tracer`] is
//!   always installed — and `update_trace_id` has no Rust counterpart.
//! - **`session.set_workflow_card(card)`** (`_create_workflow_session`, on the
//!   *caller's* session): `&dyn BaseSession` is immutable and the API lives on
//!   `AgentSession` only. The card travels on the workflow session's registered
//!   config instead.
//! - **Events** ride the `graph/hooks.rs` port (`WORKFLOW_STARTED` /
//!   `FINISHED` / `ERROR`); `WORKFLOW_CANCELLED` has no Rust emission point
//!   (no cancellation exception).
//! - **`_WorkflowMeta` (workflow.py:73-95) is not ported**: the metaclass
//!   wraps *every* public method of *every* `Workflow` subclass in
//!   task-group + `_validate_or_set_card` AOP — implicit cross-cutting the
//!   design rejects (§8.3: no metaclass magic). Task-scoping arrives
//!   explicitly in `invoke`/`stream` (C28); `Workflow` here is not
//!   subclassable-AOP'd, and the runner-level event emission lands in the
//!   runner phase.
//! - **`ComponentComposable | Executable` union** (facade `add_workflow_comp`
//!   hint): collapsed to `&dyn ComponentComposable`. The engine path calls
//!   `add_component` (a `ComponentComposable` method); Python would
//!   `AttributeError` on a bare `Executable` anyway.
//! - **`_is_streaming` is set-once** — Python sets it `True` inside the
//!   `response_mode == "streaming"` branch and has no reset path; repeated
//!   `set_end_comp` calls with a non-streaming mode don't clear it. Faithful.
//! - **`draw` drops `output_format` and `**kwargs`** (`workflow.py:471-500`).
//!   The `"png"`/`"svg"` arms render through the `mermaid.ink` web service
//!   (`drawable.py:130-136,265-274`), which the port does not do (design
//!   §10.1) — with the two image formats unported the `str | bytes` return
//!   collapses to `Result<String, BaseError>`, and `**kwargs` existed only to
//!   forward extra rendering options to them. The `"mermaid"` arm is
//!   [`Workflow::draw`], which is [`BaseWorkflow::to_mermaid`] verbatim.
//! - Chaining returns `Result<&mut Self, BaseError>` — Python raises, Rust
//!   propagates (no-panic rule).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::common::constants::{CONFIG_KEY, END_FRAME, INPUTS_KEY, INTERACTION};
use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::common::utils::format_with_schema_skip_validate;
use crate::graph::error::GraphError;
use crate::graph::hooks::{events, EventPayload};
use crate::graph::io::ComponentAbility;
use crate::graph::stream_actor::StreamActorManager;
use crate::graph::{CompiledGraph, EdgeSource, ExecutableGraph, Router, StreamTopology};
use crate::session::constants::{
    WORKFLOW_EXECUTE_TIMEOUT, WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT, WORKFLOW_STREAM_FRAME_TIMEOUT,
};
use crate::session::interaction::InteractiveInput;
use crate::session::internal::{
    BaseSession, BaseTraceAdapter, NodeSession, SubWorkflowSession, WorkflowSession,
};
use crate::session::stream::{OutputSchema, StreamMode};
use crate::session::stream_emitter::StreamWriterManager;
use crate::session::tracer::tracer::Tracer;
use crate::session::tracer::workflow_utils::{trace_workflow_done, trace_workflow_start};
use crate::store::checkpoint::CheckpointSession;
use crate::workflow::base::{is_truthy, WorkflowCard, WorkflowExecutionState, WorkflowOutput};
use crate::workflow::components::ComponentComposable;
use crate::workflow::config::{WorkflowConfig, WorkflowSpec};
use crate::workflow::engine::{graph_error_to_base, AddWorkflowCompArgs, BaseWorkflow};
use crate::workflow::visualization::ExpandSubgraph;

/// A directed graph of components that process data (Python `Workflow`,
/// workflow.py:98).
///
/// Construction is **incremental dual-write** (增量双写): every call below
/// writes both the Pregel graph and the workflow spec (plus the stream-actor
/// registry for stream edges) — see [`BaseWorkflow`]. Execution ([`invoke`] /
/// [`stream`] / the sub-workflow pair) arrives with C28 and runs through the
/// same engine; the built graph stays reachable via
/// [`Workflow::internal_mut`].
///
/// [`invoke`]: Workflow::invoke
/// [`stream`]: Workflow::stream
pub struct Workflow {
    internal: BaseWorkflow,
    end_comp_id: String,
    is_streaming: bool,
}

impl Workflow {
    /// Python `__init__(card, **kwargs)` with an explicit card; the
    /// `card=None` branch (`WorkflowCard(id=uuid.uuid4().hex)`) is
    /// `Workflow::new(WorkflowCard::default())`.
    pub fn new(card: WorkflowCard) -> Self {
        Self::from_config(WorkflowConfig::new(card))
    }

    /// Python `__init__(card, **kwargs)` when kwargs carry more than the card
    /// (e.g. `workflow_max_nesting_depth`): the config travels whole.
    /// A spec inside the config is **not replayed** into the graph — Python's
    /// `BaseWorkflow(config, graph)` starts from an empty graph too; the spec
    /// is consumed at compile time.
    pub fn from_config(config: WorkflowConfig) -> Self {
        Self {
            internal: BaseWorkflow::new(config, crate::graph::PregelGraph::new()),
            end_comp_id: String::new(),
            is_streaming: false,
        }
    }

    /// Python `card` property.
    pub fn card(&self) -> &WorkflowCard {
        &self.internal.config().card
    }

    /// The engine (Python's private `_internal`).
    pub fn internal(&self) -> &BaseWorkflow {
        &self.internal
    }

    /// The engine, mutable (Python's private `_internal`; the facade itself
    /// needs no mutation beyond construction).
    pub fn internal_mut(&mut self) -> &mut BaseWorkflow {
        &mut self.internal
    }

    /// Python `_end_comp_id` (empty string until `set_end_comp` runs).
    pub fn end_comp_id(&self) -> &str {
        &self.end_comp_id
    }

    /// Python `_is_streaming` — set (never cleared) by `set_end_comp` with
    /// `response_mode = "streaming"`.
    pub fn is_streaming(&self) -> bool {
        self.is_streaming
    }

    /// Python `set_start_comp` (workflow.py:136-167): register + mark as the
    /// start node, with `wait_for_all=False` and only the batch schemas.
    pub fn set_start_comp(
        &mut self,
        start_comp_id: &str,
        component: &dyn ComponentComposable,
        inputs_schema: Option<Value>,
        outputs_schema: Option<Value>,
        name: Option<&str>,
    ) -> Result<&mut Self, BaseError> {
        let args = AddWorkflowCompArgs {
            wait_for_all: Some(false),
            inputs_schema,
            outputs_schema,
            name: name.map(str::to_string),
            ..Default::default()
        };
        self.internal
            .add_workflow_comp(start_comp_id, component, args)?;
        self.internal.start_comp(start_comp_id)?;
        Ok(self)
    }

    /// Python `add_workflow_comp` (workflow.py:169-217): the full-kwargs
    /// registration. The 12 kwargs travel as [`AddWorkflowCompArgs`]
    /// (`Default` = Python's defaults).
    pub fn add_workflow_comp(
        &mut self,
        comp_id: &str,
        workflow_comp: &dyn ComponentComposable,
        args: AddWorkflowCompArgs,
    ) -> Result<&mut Self, BaseError> {
        self.internal
            .add_workflow_comp(comp_id, workflow_comp, args)?;
        Ok(self)
    }

    /// Python `set_end_comp` (workflow.py:219-277): register + mark as the
    /// end node, with the **response_mode → ability translation**
    /// (workflow.py:248-262):
    ///
    /// - `response_mode = Some("streaming")` → `STREAM` if `inputs_schema`
    ///   is given, `TRANSFORM` if `stream_inputs_schema` is given; neither →
    ///   `[STREAM]`. Marks the workflow streaming.
    /// - anything else (incl. `None`) → `[INVOKE]` + `COLLECT` if
    ///   `stream_inputs_schema` is given.
    ///
    /// `wait_for_all` is derived: `true` iff `COLLECT` or `TRANSFORM` made it
    /// into the abilities.
    pub fn set_end_comp(
        &mut self,
        end_comp_id: &str,
        component: &dyn ComponentComposable,
        inputs_schema: Option<Value>,
        outputs_schema: Option<Value>,
        stream_inputs_schema: Option<Value>,
        stream_outputs_schema: Option<Value>,
        response_mode: Option<&str>,
        name: Option<&str>,
    ) -> Result<&mut Self, BaseError> {
        let mut comp_ability: Vec<ComponentAbility> = Vec::new();
        if response_mode == Some("streaming") {
            self.is_streaming = true;
            if inputs_schema.is_some() {
                comp_ability.push(ComponentAbility::Stream);
            }
            if stream_inputs_schema.is_some() {
                comp_ability.push(ComponentAbility::Transform);
            }
            if comp_ability.is_empty() {
                comp_ability.push(ComponentAbility::Stream);
            }
        } else {
            comp_ability.push(ComponentAbility::Invoke);
            if stream_inputs_schema.is_some() {
                comp_ability.push(ComponentAbility::Collect);
            }
        }
        let wait_for_all = comp_ability.contains(&ComponentAbility::Collect)
            || comp_ability.contains(&ComponentAbility::Transform);
        let args = AddWorkflowCompArgs {
            wait_for_all: Some(wait_for_all),
            comp_ability: Some(comp_ability),
            inputs_schema,
            outputs_schema,
            stream_inputs_schema,
            stream_outputs_schema,
            name: name.map(str::to_string),
            ..Default::default()
        };
        self.internal
            .add_workflow_comp(end_comp_id, component, args)?;
        self.internal.end_comp(end_comp_id)?;
        self.end_comp_id = end_comp_id.to_string();
        Ok(self)
    }

    /// Python `add_connection` (workflow.py:279-293): a regular data edge
    /// (`src_comp_id: str | list[str]` → [`EdgeSource`]).
    pub fn add_connection(
        &mut self,
        src_comp_id: EdgeSource,
        target_comp_id: &str,
    ) -> Result<&mut Self, BaseError> {
        self.internal.add_connection(src_comp_id, target_comp_id)?;
        Ok(self)
    }

    /// Python `add_stream_connection` (workflow.py:295-309): a streaming data
    /// edge (the graph still gets a *normal* edge — see
    /// [`BaseWorkflow::add_stream_connection`]'s abstraction-leak note).
    pub fn add_stream_connection(
        &mut self,
        src_comp_id: &str,
        target_comp_id: &str,
    ) -> Result<&mut Self, BaseError> {
        self.internal
            .add_stream_connection(src_comp_id, target_comp_id)?;
        Ok(self)
    }

    /// Python `add_conditional_connection` (workflow.py:311-326): a routed
    /// edge whose target is decided at dispatch time.
    pub fn add_conditional_connection(
        &mut self,
        src_comp_id: &str,
        router: Router,
    ) -> Result<&mut Self, BaseError> {
        self.internal
            .add_conditional_connection(src_comp_id, router)?;
        Ok(self)
    }

    // ===================== visualization (C37.2) =====================

    /// Python `draw` (workflow.py:471-500): render the workflow structure as
    /// Mermaid flowchart source.
    ///
    /// Python's `output_format` kwarg is not ported (only its `"mermaid"` arm
    /// had a Rust counterpart — see the module divergences), so this is
    /// [`BaseWorkflow::to_mermaid`] under Python's public name.
    pub fn draw(
        &self,
        title: &str,
        expand_subgraph: ExpandSubgraph,
        enable_animation: bool,
    ) -> Result<String, BaseError> {
        self.internal
            .to_mermaid(title, expand_subgraph, enable_animation)
    }

    // ===================== execution (C28) =====================

    /// Python `invoke` (workflow.py:328-416): run the workflow to completion
    /// and return its [`WorkflowOutput`].
    ///
    /// Python's `is_sub` kwarg is [`Workflow::invoke_sub`] here (a separate
    /// entry point); `skip_inputs_validate` is not exposed (see the module
    /// divergences).
    pub async fn invoke(
        &mut self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
    ) -> Result<WorkflowOutput, BaseError> {
        self.validate_inputs(&inputs, false)?;
        let card = self.card().clone();
        // Python: `stream_modes=[BaseStreamMode.OUTPUT]`.
        let workflow_session =
            self.create_workflow_session(session, Some(vec![StreamMode::Output]))?;
        let invoke_timeout = workflow_session
            .config()
            .get_env(WORKFLOW_EXECUTE_TIMEOUT)
            .and_then(|v| v.as_f64());
        log::info!(
            target: "openjiuwen::workflow",
            "Begin to run workflow invoke, workflow_id='{}', workflow_name='{}'",
            card.id,
            card.name
        );
        let task = self.invoke_task(inputs, workflow_session.clone(), context);
        match execute_with_timeout(task, invoke_timeout).await {
            Ok(out) => {
                log::info!(
                    target: "openjiuwen::workflow",
                    "Succeed to run workflow invoke, workflow_id='{}', session_id='{}'",
                    card.id,
                    workflow_session.session_id()
                );
                Ok(out)
            }
            Err(e) => {
                log::error!(
                    target: "openjiuwen::workflow",
                    "Failed to run workflow invoke, workflow_id='{}', session_id='{}', error='{}'",
                    card.id,
                    workflow_session.session_id(),
                    e
                );
                Err(e)
            }
        }
    }

    /// Python `stream` (workflow.py:418-476) — same run, chunk-by-chunk.
    ///
    /// Rust shape: the chunks arrive at `on_chunk` (the crate's stream surface
    /// is callback-based; see the module divergences).
    pub async fn stream<F>(
        &mut self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        stream_modes: Option<Vec<StreamMode>>,
        mut on_chunk: F,
    ) -> Result<(), BaseError>
    where
        F: FnMut(OutputSchema),
    {
        self.validate_inputs(&inputs, false)?;
        let card = self.card().clone();
        let workflow_session = self.create_workflow_session(session, stream_modes)?;
        log::info!(
            target: "openjiuwen::workflow",
            "Begin to run workflow stream, workflow_id='{}', workflow_name='{}'",
            card.id,
            card.name
        );
        let mut idx: usize = 0;
        let mut sink = |chunk: OutputSchema| {
            log::debug!(
                target: "openjiuwen::workflow",
                "Output workflow chunk[{}], workflow_id='{}'",
                idx,
                card.id
            );
            idx += 1;
            on_chunk(chunk);
        };
        let result = self
            .stream_internal(&inputs, workflow_session, context, &mut sink)
            .await;
        drop(sink);
        if result.is_ok() {
            log::info!(
                target: "openjiuwen::workflow",
                "Succeed to run workflow stream, workflow_id='{}', total_chunks={}",
                card.id,
                idx
            );
        }
        result
    }

    /// Python `_sub_invoke` (workflow.py:592-622): run this workflow as a
    /// sub-workflow, returning either the collected stream messages (when the
    /// end component is a stream/transform component) or the end component's
    /// outputs.
    ///
    /// Python's `**kwargs` are explicit here: `context` and the `CONFIG_KEY`
    /// payload (`config`).
    pub async fn invoke_sub(
        &mut self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        config: Option<Value>,
    ) -> Result<Value, BaseError> {
        // Python reads the timeout off the OUTER session
        // (`session.get_env(WORKFLOW_EXECUTE_TIMEOUT)`, workflow.py:601).
        let stream_timeout = session
            .config()
            .get_env(WORKFLOW_EXECUTE_TIMEOUT)
            .and_then(|v| v.as_f64());
        let (sub, manager) = self.create_sub_workflow_session(session)?;
        let result = self
            .sub_invoke_inner(
                inputs,
                sub.clone(),
                manager,
                context,
                config,
                stream_timeout,
            )
            .await;
        // Python's `finally` (workflow.py:620-622).
        sub.close();
        self.internal.graph().reset();
        result
    }

    /// Python `_sub_stream` (workflow.py:624-652): the streaming variant —
    /// each sub-workflow stream frame is handed to `on_chunk` (the callback
    /// form of Python's generator).
    pub async fn stream_sub<F>(
        &mut self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        config: Option<Value>,
        mut on_chunk: F,
    ) -> Result<(), BaseError>
    where
        F: FnMut(Value),
    {
        let stream_timeout = session
            .config()
            .get_env(WORKFLOW_EXECUTE_TIMEOUT)
            .and_then(|v| v.as_f64());
        let (sub, manager) = self.create_sub_workflow_session(session)?;
        let base: Arc<dyn BaseSession> = sub.clone();
        let result = async {
            let compiled = self.internal.compile(base.clone(), context)?;
            compiled
                .invoke(
                    json!({ INPUTS_KEY: inputs, CONFIG_KEY: config }),
                    base.clone(),
                )
                .await
                .map_err(graph_error_to_base)?;
            if !self.is_streaming {
                return Ok(());
            }
            // Python counts frames for the debug log only; the frames
            // themselves are what the caller sees.
            let count = self.sub_stream_ability_count();
            for frame in drain_sub_workflow_stream(manager, count, stream_timeout).await {
                on_chunk(frame);
            }
            Ok(())
        }
        .await;
        // Python's `finally` (workflow.py:650-652).
        sub.close();
        self.internal.graph().reset();
        result
    }

    // ---- private execution helpers ----

    /// Python's `_invoke_task` closure (workflow.py:367-390): collect every
    /// chunk from `stream_internal`, then classify the outcome
    /// (`INTERACTION` seen → `InputRequired`; else the streaming flag decides
    /// between the chunks and the end component's outputs).
    async fn invoke_task(
        &mut self,
        inputs: Value,
        workflow_session: Arc<WorkflowSession>,
        context: Option<Value>,
    ) -> Result<WorkflowOutput, BaseError> {
        let mut chunks: Vec<OutputSchema> = Vec::new();
        {
            let mut collect = |chunk: OutputSchema| chunks.push(chunk);
            self.stream_internal(&inputs, workflow_session.clone(), context, &mut collect)
                .await?;
        }

        if chunks.iter().any(|c| c.type_ == INTERACTION) {
            return Ok(WorkflowOutput {
                result: json!(chunks),
                state: WorkflowExecutionState::InputRequired,
            });
        }
        if self.is_streaming {
            return Ok(WorkflowOutput {
                result: json!(chunks),
                state: WorkflowExecutionState::Completed,
            });
        }
        Ok(WorkflowOutput {
            result: workflow_session
                .state()
                .get_outputs(Some(&self.end_comp_id))
                .unwrap_or(Value::Null),
            state: WorkflowExecutionState::Completed,
        })
    }

    /// Python `_stream` (workflow.py:492-590): tracer start, the
    /// `WORKFLOW_STARTED` event, the frame timeouts, the graph run joined with
    /// the emitter drain, `WORKFLOW_FINISHED` + the `workflow_final` chunk, and
    /// the `finally` cleanup (session close + graph reset).
    async fn stream_internal<F>(
        &mut self,
        inputs: &Value,
        session: Arc<WorkflowSession>,
        context: Option<Value>,
        on_chunk: &mut F,
    ) -> Result<(), BaseError>
    where
        F: FnMut(OutputSchema),
    {
        let card = self.card().clone();
        {
            let base: &dyn BaseSession = &*session;
            trace_workflow_start(&BaseTraceAdapter::new(base), inputs.clone());
        }
        crate::graph::hooks::emit(
            events::WORKFLOW_STARTED,
            workflow_event_payload(&card, &[("inputs", inputs.clone())]),
        )
        .await;

        // Timeouts (workflow.py:508-519): the frame timeouts never exceed the
        // overall execute timeout. Python compares against `get_env`'s raw
        // value (a missing key would raise there); the Rust default is -1 =
        // "block forever", the emitter's own convention.
        let timeout = session
            .config()
            .get_env(WORKFLOW_EXECUTE_TIMEOUT)
            .and_then(|v| v.as_f64());
        let mut frame_timeout = session
            .config()
            .get_env(WORKFLOW_STREAM_FRAME_TIMEOUT)
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);
        if let Some(t) = timeout {
            if t > 0.0 && t <= frame_timeout {
                frame_timeout = t;
            }
        }
        session.config().set_envs(&HashMap::from([(
            WORKFLOW_STREAM_FRAME_TIMEOUT.to_string(),
            json!(frame_timeout),
        )]));
        let mut first_frame_timeout = session
            .config()
            .get_env(WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT)
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);
        if let Some(t) = timeout {
            if t > 0.0 && t <= first_frame_timeout {
                first_frame_timeout = t;
            }
        }
        session.config().set_envs(&HashMap::from([(
            WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT.to_string(),
            json!(first_frame_timeout),
        )]));

        let swm = session.stream_writer_manager_arc().ok_or_else(|| {
            build_error(
                StatusCode::SessionError,
                "workflow session has no stream writer manager",
            )
        })?;
        let emitter = swm.get_stream_emitter();
        let base: Arc<dyn BaseSession> = session.clone();
        let compiled = self.internal.compile(base.clone(), context)?;
        let end_comp_id = self.end_comp_id.clone();

        // Python's `stream_process` (workflow.py:527-539) — compile + invoke,
        // and on the way out (its `finally`) the done-tracer and the emitter
        // close. Closing the emitter is what ends the drain below.
        let run_session = base.clone();
        let run_emitter = emitter.clone();
        let run_inputs = inputs.clone();
        let run = async move {
            let result = compiled
                .invoke(
                    json!({ INPUTS_KEY: run_inputs, CONFIG_KEY: Value::Null }),
                    run_session.clone(),
                )
                .await;
            let outputs = run_session
                .state()
                .get_outputs(Some(&end_comp_id))
                .unwrap_or(Value::Null);
            trace_workflow_done(&BaseTraceAdapter::new(&*run_session), outputs);
            run_emitter.close().await;
            result.map_err(graph_error_to_base)
        };
        let drain = swm.stream_output(
            secs_to_ms(first_frame_timeout),
            secs_to_ms(frame_timeout),
            true,
            |frame: OutputSchema| on_chunk(frame),
        );
        let (run_result, drain_result) = tokio::join!(run, drain);

        // Python's drain-loop error arm wins over the background task's own
        // failure (the drain is the `async for` the caller sees).
        let outcome = match (run_result, drain_result) {
            (_, Err(e)) => Err(e),
            (Err(e), _) => Err(e),
            // The graph's return value is unused (Python's `stream_process`
            // discards it too — outputs are read from the state).
            (Ok(_), Ok(())) => Ok(()),
        };
        if let Err(e) = &outcome {
            crate::graph::hooks::emit(
                events::WORKFLOW_ERROR,
                workflow_event_payload(&card, &[("error", json!(e.to_string()))]),
            )
            .await;
            log::warn!(
                target: "openjiuwen::workflow",
                "Failed to run workflow stream, workflow_id='{}', error='{}'",
                card.id,
                e
            );
        }

        // `_stream`'s finally (workflow.py:583-588).
        session.close();
        self.internal.reset();
        outcome?;

        // Python then reports the run as finished and hands out the final
        // chunk when there are results (workflow.py:549-557; `if results:` is
        // Python truthiness, not "not None").
        let results = session.state().get_outputs(Some(&self.end_comp_id));
        crate::graph::hooks::emit(
            events::WORKFLOW_FINISHED,
            workflow_event_payload(
                &card,
                &[("outputs", results.clone().unwrap_or(Value::Null))],
            ),
        )
        .await;
        if let Some(results) = results {
            if is_truthy(&results) {
                on_chunk(OutputSchema::new("workflow_final", 0, results));
            }
        }
        Ok(())
    }

    /// Python `_sub_invoke`'s body after the session exists (workflow.py:
    /// 594-618).
    async fn sub_invoke_inner(
        &mut self,
        inputs: Value,
        sub: Arc<SubWorkflowSession>,
        manager: Arc<StreamActorManager>,
        context: Option<Value>,
        config: Option<Value>,
        stream_timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        let base: Arc<dyn BaseSession> = sub.clone();
        let compiled = self.internal.compile(base.clone(), context)?;
        compiled
            .invoke(json!({ INPUTS_KEY: inputs, CONFIG_KEY: config }), base)
            .await
            .map_err(graph_error_to_base)?;

        if self.is_streaming {
            let count = self.sub_stream_ability_count();
            let messages = drain_sub_workflow_stream(manager, count, stream_timeout).await;
            if !messages.is_empty() {
                return Ok(json!({ "stream": messages }));
            }
        }

        // Python: `NodeSession(sub_workflow_session, self._end_comp_id)` then
        // `node_session.state().get_outputs(output_key)` (workflow.py:613-618).
        let node_base: Arc<dyn BaseSession> = sub.clone();
        let node_session = NodeSession::new(node_base, &self.end_comp_id, None, false);
        Ok(node_session
            .state()
            .get_outputs(Some(&self.end_comp_id))
            .unwrap_or(Value::Null))
    }

    /// Python `_create_workflow_session` `is_sub=False` branch (workflow.py:
    /// 707-733): the execution session — envs inherited, spec abilities
    /// auto-completed, config registered, stream-writer manager + tracer
    /// installed, and the actor manager built from the session itself.
    fn create_workflow_session(
        &mut self,
        session: Arc<dyn BaseSession>,
        stream_modes: Option<Vec<StreamMode>>,
    ) -> Result<Arc<WorkflowSession>, BaseError> {
        let card = self.card().clone();
        // Python: `session.set_workflow_card(self._card)` on the CALLER's
        // session — impossible here (see the module divergences).
        let mut workflow_session = WorkflowSession::new(
            Some(&card.id),
            session.parent(),
            Some(session.session_id()),
            None,
            None,
        );
        workflow_session
            .config()
            .set_envs(&session.config().get_envs());
        self.internal.auto_complete_abilities()?;
        workflow_session
            .config()
            .add_workflow_config(&card.id, config_value(self.internal.config())?)?;

        // Python sets the actor manager first; Rust has to build the session's
        // `Arc` before the manager can borrow it, so the `&mut` setters run
        // first and the manager (whose setter is `&self`) last. The manager
        // only reads config, so the order is immaterial.
        let swm = Arc::new(StreamWriterManager::new(stream_modes));
        workflow_session.set_stream_writer_manager(swm.clone());
        // Python: inherit `parent.tracer()` when present, else build one (and
        // `update_trace_id` an inherited one). The Rust session starts
        // traceless, so the build branch always runs (see the divergences).
        let tracer = Arc::new(Tracer::new());
        tracer.init(swm.clone(), workflow_session.callback_manager_arc());
        workflow_session.set_tracer(tracer);

        let shared: Arc<WorkflowSession> = Arc::new(workflow_session);
        let base: Arc<dyn BaseSession> = shared.clone();
        let manager = Arc::new(self.build_actor_manager(&base, false)?);
        shared.set_actor_manager(manager);
        Ok(shared)
    }

    /// Python `_create_workflow_session` `is_sub=True` branch (workflow.py:
    /// 734-746): a [`SubWorkflowSession`] over the caller's session, with a
    /// sub-graph actor manager. Returns the concrete manager alongside the
    /// session — the sub-workflow stream's receiving half lives on it
    /// (`take_sub_workflow_stream_receiver`), which the trait does not expose.
    fn create_sub_workflow_session(
        &mut self,
        session: Arc<dyn BaseSession>,
    ) -> Result<(Arc<SubWorkflowSession>, Arc<StreamActorManager>), BaseError> {
        let card = self.card().clone();
        self.internal.auto_complete_abilities()?;
        let node_id = session.node_id().unwrap_or("").to_string();
        let node_type = session.node_type().map(str::to_string);
        let sub = Arc::new(SubWorkflowSession::new(
            session,
            &node_id,
            node_type.as_deref(),
            &card.id,
        ));
        sub.config()
            .add_workflow_config(&card.id, config_value(self.internal.config())?)?;
        let base: Arc<dyn BaseSession> = sub.clone();
        let manager = Arc::new(self.build_actor_manager(&base, true)?);
        sub.set_actor_manager(manager.clone());
        Ok((sub, manager))
    }

    /// Python's `ActorManager(self._internal.config().spec,
    /// self._internal.stream_actor(), sub_graph=..., session=...)`
    /// (workflow.py:718-719 / 738-740).
    ///
    /// The two `self.internal` reads below are immutable and sequential (the
    /// spec was materialized by the preceding `auto_complete_abilities`), so
    /// they can be borrowed at once unlike a `&mut` spec accessor.
    fn build_actor_manager(
        &self,
        session: &Arc<dyn BaseSession>,
        sub_graph: bool,
    ) -> Result<StreamActorManager, BaseError> {
        let spec: &WorkflowSpec = self.internal.config().spec.as_ref().ok_or_else(|| {
            build_error(
                StatusCode::SessionError,
                "workflow spec is missing after ability completion",
            )
        })?;
        StreamActorManager::new(spec, self.internal.stream_actor(), sub_graph, session)
    }

    /// The end component's stream-ability count (Python's
    /// `stream_ability_count` sum over `[STREAM, TRANSFORM]`, workflow.py:
    /// 598-600).
    fn sub_stream_ability_count(&self) -> usize {
        let spec = match self.internal.config().spec.as_ref() {
            Some(spec) => spec,
            None => return 0,
        };
        match spec.comp_configs.get(&self.end_comp_id) {
            Some(node) => node
                .abilities
                .iter()
                .filter(|a| matches!(a, ComponentAbility::Stream | ComponentAbility::Transform))
                .count(),
            None => 0,
        }
    }

    /// Python `_validate_inputs` (workflow.py:748-756): validate the inputs
    /// against the card's `input_params`. The `format_with_schema` result is
    /// discarded upstream (Python assigns a local it never uses), so only the
    /// error matters.
    fn validate_inputs(&self, inputs: &Value, skip_validate: bool) -> Result<(), BaseError> {
        let schema = match self.card().input_params.as_ref() {
            Some(schema) => schema,
            None => return Ok(()),
        };
        // Python `_validate_inputs` (workflow.py:746) guards the schema check
        // with `not isinstance(inputs, InteractiveInput)`: a resumed
        // interactive payload is a `{user_inputs, raw_inputs}` envelope, not a
        // query, so validating it against the workflow's input schema would
        // always fail. The wire shape stands in for `isinstance` (module docs)
        // - the same discriminator the checkpointer hook uses.
        if InteractiveInput::is_serialized_shape(inputs) {
            return Ok(());
        }
        if let Err(e) = format_with_schema_skip_validate(inputs, schema, skip_validate) {
            return Err(build_error_with_kv(
                StatusCode::WorkflowExecuteInputInvalid,
                "",
                &[
                    ("inputs", inputs.clone()),
                    (
                        "reason",
                        json!(format!("input validation failed against schema: {e}")),
                    ),
                    ("workflow", json!(self.card().to_str())),
                ],
            ));
        }
        Ok(())
    }
}

// ---- execution helpers (Python module-level / closure bodies) ----

/// Python's `_execute_with_timeout` (workflow.py:654-693): run the task under
/// `timeout` seconds when it is set and positive, mapping the expiry to
/// `WORKFLOW_EXECUTION_TIMEOUT`.
///
/// Python also re-raises the task's `BaseError` untouched (the `?`/match here)
/// and converts `RecursionError` to `WORKFLOW_EXECUTION_ERROR` — Rust's graph
/// surfaces its own recursion budget as [`GraphError::RecursionLimit`], which
/// [`graph_error_to_base`] maps the same way.
///
/// Python's timeout error passes `timeout=timeout, card=self._card`; the
/// template only knows `{timeout}` and `{workflow}`, so `workflow` renders
/// `<missing:workflow>` — preserved verbatim.
async fn execute_with_timeout<T, F>(task: F, timeout: Option<f64>) -> Result<T, BaseError>
where
    F: std::future::Future<Output = Result<T, BaseError>>,
{
    match timeout.filter(|t| *t > 0.0) {
        Some(secs) => tokio::time::timeout(Duration::from_secs_f64(secs), task)
            .await
            .map_err(|_| {
                build_error_with_kv(
                    StatusCode::WorkflowExecutionTimeout,
                    "",
                    &[("timeout", json!(secs))],
                )
            })?,
        None => task.await,
    }
}

/// The sub-workflow stream receive loop (Python `_sub_invoke`/`_sub_stream`,
/// workflow.py:600-612 / 634-646): pull frames until as many `END_FRAME`
/// sentinels as the end component has stream abilities have arrived.
///
/// Wire convention (see `graph::stream_actor`'s module docs): data frames ride
/// in `payload`, the sentinel is `type = END_FRAME`.
async fn drain_sub_workflow_stream(
    manager: Arc<StreamActorManager>,
    mut stream_ability_count: usize,
    timeout_secs: Option<f64>,
) -> Vec<Value> {
    let mut messages = Vec::new();
    if stream_ability_count == 0 {
        return messages;
    }
    let mut rx = match manager.take_sub_workflow_stream_receiver() {
        Some(rx) => rx,
        None => return messages,
    };
    let timeout = timeout_secs
        .filter(|t| *t > 0.0)
        .map(Duration::from_secs_f64);
    while stream_ability_count > 0 {
        let frame = match timeout {
            Some(d) => match tokio::time::timeout(d, rx.recv()).await {
                Ok(frame) => frame,
                // Python's `receive(timeout)` yields None on expiry and the
                // loop retries.
                Err(_) => continue,
            },
            None => rx.recv().await,
        };
        let frame = match frame {
            Some(frame) => frame,
            // Python's receive also yields None here and would retry forever;
            // Rust's `recv()` None means every sender is gone (the stream is
            // over), so the loop ends — the only divergence, and it prevents
            // an unbounded spin.
            None => break,
        };
        if frame.type_ == END_FRAME {
            stream_ability_count -= 1;
            continue;
        }
        messages.push(frame.payload);
    }
    messages
}

/// A registered workflow config as a serialized `Value`
/// (`Config::add_workflow_config` takes the wire form).
///
/// `pub(crate)` for `LoopGroup::on_invoke` (`loop_comp.py:154-158`), which
/// registers its own config on the loop session exactly the way
/// `Workflow::invoke` does here. C32.2.
pub(crate) fn config_value(config: &WorkflowConfig) -> Result<Value, BaseError> {
    serde_json::to_value(config).map_err(|e| {
        build_error(
            StatusCode::SessionError,
            format!("failed to serialize workflow config: {e}"),
        )
    })
}

/// Python `trigger(event, workflow_id=..., workflow_name=..., **extra)` — the
/// common payload prefix every workflow event carries.
fn workflow_event_payload(card: &WorkflowCard, extra: &[(&str, Value)]) -> EventPayload {
    let mut payload = Map::new();
    payload.insert("workflow_id".to_string(), json!(card.id));
    payload.insert("workflow_name".to_string(), json!(card.name));
    for (key, value) in extra {
        payload.insert((*key).to_string(), value.clone());
    }
    payload
}

/// Seconds → milliseconds for the emitter's timeout parameters (`<= 0` means
/// "block forever", the emitter's own convention).
fn secs_to_ms(secs: f64) -> i64 {
    if secs > 0.0 {
        (secs * 1000.0).round() as i64
    } else {
        -1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::base::Graph;
    use crate::graph::executable::{Executable, GraphStream, InputValue};
    use crate::graph::io::ComponentAbility;
    use crate::graph::pregel::router::{FnSelector, SessionFnSelector};
    use crate::session::constants::FORCE_DEL_WORKFLOW_STATE_KEY;
    use crate::session::interaction::InteractiveInput;
    use crate::session::node_session_api::NodeSessionApi;
    use crate::store::checkpoint::{get_default_checkpointer, Checkpointer};
    use crate::workflow::components::flow::{
        AdvancedLoopComponent, BranchComponent, BranchCondition, BranchRouter, End,
        IntermediateLoopVarCallback, LoopBreakComponent, LoopComponent, LoopGroup,
        LoopSetVariableComponent, OutputCallback, Start, SubWorkflowComponent,
    };
    use crate::workflow::components::{
        ArrayCondition, ComponentComposable, ComponentExecutable, NumberCondition,
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// A no-op executable — construction never runs it.
    struct StubExecutable;
    impl Executable for StubExecutable {}

    /// Records the `wait_for_all` each registration arrived with (the graph's
    /// waits set is private — this is how the facade's derivation of
    /// `wait_for_all` is observed).
    struct RecordingComposable(Mutex<Vec<(String, bool)>>);

    impl RecordingComposable {
        fn new() -> Self {
            Self(Mutex::new(Vec::new()))
        }

        fn calls(&self) -> Vec<(String, bool)> {
            self.0.lock().expect("lock").clone()
        }
    }

    impl ComponentComposable for RecordingComposable {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(StubExecutable)
        }

        fn add_component(
            &self,
            graph: &mut dyn Graph,
            node_id: &str,
            wait_for_all: bool,
        ) -> Result<(), BaseError> {
            self.0
                .lock()
                .expect("lock")
                .push((node_id.to_string(), wait_for_all));
            graph
                .add_node(node_id, self.to_executable(), wait_for_all)
                .map(|_| ())
        }
    }

    fn spec_of(wf: &Workflow) -> &crate::workflow::config::WorkflowSpec {
        wf.internal()
            .config()
            .spec
            .as_ref()
            .expect("spec is Some after any write")
    }

    fn new_wf() -> Workflow {
        Workflow::new(WorkflowCard::default())
    }

    #[test]
    fn new_and_from_config_initial_state() {
        let card = WorkflowCard {
            name: "demo".into(),
            ..WorkflowCard::default()
        };
        let wf = Workflow::new(card);
        assert_eq!(wf.card().name, "demo");
        assert_eq!(wf.end_comp_id(), "");
        assert!(!wf.is_streaming());
        // The facade handed the same card to the engine's config.
        assert_eq!(wf.internal().config().card.id, wf.card().id);

        let mut config = WorkflowConfig::new(WorkflowCard::default());
        config.workflow_max_nesting_depth = 7;
        let wf2 = Workflow::from_config(config);
        assert_eq!(wf2.internal().config().workflow_max_nesting_depth, 7);
        assert_eq!(wf2.end_comp_id(), "");
        assert!(!wf2.is_streaming());
    }

    #[test]
    fn set_start_comp_registers_with_false_wait_for_all_and_marks_start() {
        let mut wf = new_wf();
        let comp = RecordingComposable::new();
        wf.set_start_comp("s", &comp, Some(json!({"q": 1})), None, Some("pretty"))
            .expect("set start");

        // Registration saw wait_for_all=false explicitly (workflow.py:162).
        assert_eq!(comp.calls(), vec![("s".to_string(), false)]);
        // Spec: NodeSpec + start_nodes.
        let spec = spec_of(&wf);
        assert_eq!(
            spec.comp_configs["s"]
                .io_configs
                .as_ref()
                .unwrap()
                .inputs_schema,
            Some(json!({"q": 1}))
        );
        assert_eq!(spec.comp_configs["s"].name.as_deref(), Some("pretty"));
        assert_eq!(spec.start_nodes, vec!["s".to_string()]);
        // Graph: the node exists.
        assert!(wf.internal().graph().get_nodes().contains_key("s"));
    }

    #[test]
    fn set_end_comp_translates_response_mode_streaming() {
        // workflow.py:248-262, the streaming arm.
        struct Case {
            inputs: Option<Value>,
            stream_inputs: Option<Value>,
            want: Vec<ComponentAbility>,
            want_wait: bool,
        }
        let cases = [
            // both schemas → [STREAM, TRANSFORM], wait_for_all=true
            Case {
                inputs: Some(json!({"a": 1})),
                stream_inputs: Some(json!({"b": 2})),
                want: vec![ComponentAbility::Stream, ComponentAbility::Transform],
                want_wait: true,
            },
            // inputs only → [STREAM]
            Case {
                inputs: Some(json!({"a": 1})),
                stream_inputs: None,
                want: vec![ComponentAbility::Stream],
                want_wait: false,
            },
            // stream_inputs only → [TRANSFORM], wait
            Case {
                inputs: None,
                stream_inputs: Some(json!({"b": 2})),
                want: vec![ComponentAbility::Transform],
                want_wait: true,
            },
            // neither → bare [STREAM]
            Case {
                inputs: None,
                stream_inputs: None,
                want: vec![ComponentAbility::Stream],
                want_wait: false,
            },
        ];
        for (i, case) in cases.iter().enumerate() {
            let mut wf = new_wf();
            let comp = RecordingComposable::new();
            wf.set_end_comp(
                "e",
                &comp,
                case.inputs.clone(),
                None,
                case.stream_inputs.clone(),
                None,
                Some("streaming"),
                None,
            )
            .expect("set end");
            assert!(wf.is_streaming(), "case {i} must be streaming");
            assert_eq!(
                spec_of(&wf).comp_configs["e"].abilities,
                case.want,
                "case {i}"
            );
            assert_eq!(
                comp.calls(),
                vec![("e".to_string(), case.want_wait)],
                "case {i}"
            );
            assert_eq!(wf.end_comp_id(), "e");
            assert!(wf.internal().graph().get_nodes()["e"].is_end_node());
        }
    }

    #[test]
    fn set_end_comp_translates_non_streaming_modes() {
        // The else-arm: None / "batch" / any other string → [INVOKE] (+COLLECT
        // when stream_inputs_schema is given); is_streaming stays false.
        for mode in [None, Some("batch"), Some("invoke")] {
            let mut wf = new_wf();
            let comp = RecordingComposable::new();
            wf.set_end_comp("e", &comp, None, None, None, None, mode, None)
                .expect("set end");
            assert!(!wf.is_streaming(), "mode {mode:?}");
            assert_eq!(
                spec_of(&wf).comp_configs["e"].abilities,
                vec![ComponentAbility::Invoke]
            );
            assert_eq!(comp.calls(), vec![("e".to_string(), false)]);

            // stream_inputs_schema present → COLLECT joins, wait_for_all=true.
            let mut wf2 = new_wf();
            let comp2 = RecordingComposable::new();
            wf2.set_end_comp(
                "e",
                &comp2,
                None,
                None,
                Some(json!({"s": 1})),
                None,
                mode,
                None,
            )
            .expect("set end");
            assert!(!wf2.is_streaming(), "mode {mode:?}");
            assert_eq!(
                spec_of(&wf2).comp_configs["e"].abilities,
                vec![ComponentAbility::Invoke, ComponentAbility::Collect]
            );
            assert_eq!(comp2.calls(), vec![("e".to_string(), true)]);
        }
    }

    #[test]
    fn is_streaming_is_set_once_and_never_reset() {
        // Python has no else-branch resetting it — a later non-streaming
        // set_end_comp keeps the flag.
        let mut wf = new_wf();
        let comp = RecordingComposable::new();
        wf.set_end_comp("e1", &comp, None, None, None, None, Some("streaming"), None)
            .expect("first");
        assert!(wf.is_streaming());
        wf.set_end_comp("e2", &comp, None, None, None, None, None, None)
            .expect("second");
        assert!(wf.is_streaming(), "still streaming after non-streaming end");
        assert_eq!(wf.end_comp_id(), "e2");
    }

    #[test]
    fn facade_methods_chain_through_results() -> Result<(), BaseError> {
        // The `-> Result<&mut Self, _>` chain (Python returns Self).
        let mut wf = new_wf();
        let comp = RecordingComposable::new();
        wf.set_start_comp("s", &comp, None, None, None)?
            .add_workflow_comp("m", &comp, AddWorkflowCompArgs::default())?
            .add_workflow_comp("s2", &comp, AddWorkflowCompArgs::default())?
            .add_connection(EdgeSource::Single("s".into()), "m")?
            .add_stream_connection("m", "s2")?
            .set_end_comp("z", &comp, None, None, None, None, Some("streaming"), None)?;
        assert_eq!(wf.end_comp_id(), "z");
        let spec = spec_of(&wf);
        assert_eq!(spec.edges.get("s"), Some(&vec!["m".to_string()]));
        assert_eq!(spec.stream_edges.get("m"), Some(&vec!["s2".to_string()]));
        // wait_for_all per call: s=false (start), m/s2=false (default
        // None→false), z=false (streaming, bare [STREAM]).
        assert_eq!(
            comp.calls(),
            vec![
                ("s".to_string(), false),
                ("m".to_string(), false),
                ("s2".to_string(), false),
                ("z".to_string(), false),
            ]
        );
        Ok(())
    }

    #[test]
    fn add_conditional_connection_passthrough_rejects_empty_src() {
        let mut wf = new_wf();
        let err = wf
            .add_conditional_connection("", Arc::new(FnSelector(Vec::new)))
            .err()
            .expect("empty src must error");
        assert!(
            err.to_string()
                .contains("src_comp_id cannot be empty or None"),
            "{err}"
        );
    }

    #[test]
    fn facade_errors_propagate_validation() {
        // An invalid comp_id surfaces through the facade chain (Python raises
        // through the same _validate_comp_id).
        let mut wf = new_wf();
        let comp = RecordingComposable::new();
        let err = wf
            .set_start_comp("bad id", &comp, None, None, None)
            .err()
            .expect("invalid id must error");
        assert!(err.to_string().contains("only support letters"), "{err}");
        // Nothing was registered.
        assert!(comp.calls().is_empty());
        assert!(spec_of(&wf).start_nodes.is_empty());
    }

    // ================= C28: the execution surface =================
    // (workflow.py:328-780 / _workflow.py:293-311)

    /// The C28 fixture component: `invoke` returns a fixed value, `stream`
    /// yields fixed items. Python's `to_executable` default returns `self`
    /// (an `isinstance` probe); the static analogue is `Arc::new(self.clone())`
    /// — hence `Clone` (see [`ComponentComposable::to_executable`]'s docs).
    #[derive(Clone)]
    struct EchoComponent {
        value: Value,
        stream_items: Vec<Value>,
    }

    impl EchoComponent {
        /// Batch out: `invoke` answers with `value`.
        fn invoker(value: Value) -> Self {
            Self {
                value,
                stream_items: Vec::new(),
            }
        }

        /// Stream out: `stream` yields `items` in order.
        fn streamer(items: Vec<Value>) -> Self {
            Self {
                value: Value::Null,
                stream_items: items,
            }
        }
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for EchoComponent {
        async fn invoke(
            &self,
            _inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(self.value.clone())
        }

        async fn stream(
            &self,
            _inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let items: Vec<Result<Value, BaseError>> =
                self.stream_items.iter().cloned().map(Ok).collect();
            Ok(Box::pin(futures::stream::iter(items)))
        }
    }

    impl ComponentComposable for EchoComponent {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// A root [`WorkflowSession`] usable as the `session` argument. Its parent
    /// is `None`, so `config()` reads the session's own copy — where tests seed
    /// envs (`_execute_timeout`) for the timeout plumbing.
    fn outer_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(None, None, Some("outer"), None, None))
    }

    /// `start -> end`, non-streaming: both nodes run their `invoke`.
    fn linear_workflow(end: EchoComponent) -> Workflow {
        let mut card = WorkflowCard::default();
        card.id = "linear".to_string();
        card.name = "linear-wf".to_string();
        let mut wf = Workflow::new(card);
        let start = EchoComponent::invoker(json!({"from": "start"}));
        wf.set_start_comp("start", &start, None, None, None)
            .expect("set start");
        wf.set_end_comp("end", &end, None, None, None, None, None, None)
            .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "end")
            .expect("connect");
        wf
    }

    #[tokio::test]
    async fn invoke_runs_the_graph_and_returns_the_end_component_output() {
        // workflow.py:328-416: the non-streaming arm reads the end component's
        // outputs out of the session state (workflow.py:385-390).
        let mut wf = linear_workflow(EchoComponent::invoker(json!({"answer": 42})));
        let out = wf
            .invoke(json!({}), outer_session(), None)
            .await
            .expect("invoke");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"answer": 42}));
    }

    #[tokio::test]
    async fn stream_hands_out_chunks_and_a_workflow_final_chunk() {
        // workflow.py:492-590: the streaming arm ends with the
        // `workflow_final` chunk when the run produced results.
        let mut wf = linear_workflow(EchoComponent::invoker(json!({"answer": 42})));
        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        wf.stream(json!({}), outer_session(), None, None, move |chunk| {
            sink.lock().expect("lock").push(chunk);
        })
        .await
        .expect("stream");

        let chunks = chunks.lock().expect("lock").clone();
        let last = chunks.last().expect("at least the final chunk");
        assert_eq!(last.type_, "workflow_final");
        assert_eq!(last.payload, json!({"answer": 42}));
    }

    #[tokio::test]
    async fn invoke_on_a_streaming_workflow_returns_the_collected_chunks() {
        // `response_mode="streaming"` marks the workflow streaming
        // (workflow.py:248-262); `_invoke_task` then returns the chunks rather
        // than the end outputs (workflow.py:379-384).
        let mut card = WorkflowCard::default();
        card.id = "streaming".to_string();
        let mut wf = Workflow::new(card);
        let start = EchoComponent::invoker(json!({"from": "start"}));
        let end = EchoComponent::streamer(vec![json!({"t": 1}), json!({"t": 2})]);
        wf.set_start_comp("start", &start, None, None, None)
            .expect("set start");
        wf.set_end_comp(
            "end",
            &end,
            Some(json!({"type": "object"})),
            None,
            None,
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "end")
            .expect("connect");
        assert!(wf.is_streaming());

        let out = wf
            .invoke(json!({}), outer_session(), None)
            .await
            .expect("invoke");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        let chunks = out.result.as_array().expect("chunks array").clone();
        assert!(!chunks.is_empty(), "streaming invoke collects chunks");
    }

    #[tokio::test]
    async fn invoke_sub_returns_the_end_component_outputs() {
        // workflow.py:592-622: the non-streaming sub-workflow arm reads the end
        // component's outputs through a NodeSession over the sub session.
        let mut wf = linear_workflow(EchoComponent::invoker(json!({"sub": true})));
        // Python's caller is a node wrapper — the sub session is built over it.
        let parent = outer_session();
        let node: Arc<dyn BaseSession> = Arc::new(NodeSession::new(parent, "host", None, false));
        let out = wf
            .invoke_sub(json!({}), node, None, None)
            .await
            .expect("invoke_sub");
        assert_eq!(out, json!({"sub": true}));
    }

    #[tokio::test]
    async fn invoke_rejects_inputs_that_violate_the_card_schema() {
        // workflow.py:748-756: the card's `input_params` gate the inputs.
        let mut card = WorkflowCard::default();
        card.id = "validated".to_string();
        card.input_params = Some(json!({
            "type": "object",
            "properties": {"q": {"type": "string"}},
            "required": ["q"],
        }));
        let mut wf = Workflow::new(card);
        let start = EchoComponent::invoker(json!({"ok": true}));
        wf.set_start_comp("start", &start, None, None, None)
            .expect("set start");
        let end = EchoComponent::invoker(json!({"ok": true}));
        wf.set_end_comp("end", &end, None, None, None, None, None, None)
            .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "end")
            .expect("connect");

        // The graph never runs: validation precedes session creation.
        let err = wf
            .invoke(json!({}), outer_session(), None)
            .await
            .err()
            .expect("missing `q` must be rejected");
        assert_eq!(err.code(), StatusCode::WorkflowExecuteInputInvalid.code());
        assert!(
            err.to_string()
                .contains("input validation failed against schema"),
            "{err}"
        );
        // The valid shape goes through.
        let out = wf
            .invoke(json!({"q": "hi"}), outer_session(), None)
            .await
            .expect("valid inputs");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
    }

    #[tokio::test]
    async fn compile_rejects_a_sub_workflow_beyond_the_nesting_limit() {
        // _workflow.py:293-311: the sub-workflow arm compares this session's
        // nesting depth against the MAIN workflow config's limit.
        let mut wf = linear_workflow(EchoComponent::invoker(json!({"x": 1})));
        let parent = outer_session();
        parent
            .config()
            .add_workflow_config(
                "main",
                json!({
                    "card": {"id": "main", "name": "main-wf"},
                    "workflow_max_nesting_depth": 0,
                }),
            )
            .expect("register main config");
        // `outer_session()` has workflow_id "" -> main_workflow_id falls back to
        // its session id; register the config under that too.
        parent
            .config()
            .add_workflow_config(
                "outer",
                json!({
                    "card": {"id": "main", "name": "main-wf"},
                    "workflow_max_nesting_depth": 0,
                }),
            )
            .expect("register main config");

        let sub = Arc::new(SubWorkflowSession::new(parent, "host", None, "linear"));
        // Session depth 0 -> sub depth 1 > limit 0.
        let err = wf
            .invoke_sub(json!({}), sub, None, None)
            .await
            .err()
            .expect("nesting over the limit must error");
        assert_eq!(err.code(), StatusCode::WorkflowCompileError.code());
        let msg = err.to_string();
        assert!(
            msg.contains("workflow nesting hierarchy is too big, must <= 0"),
            "{msg}"
        );
        // Python passes the MAIN config's card (`workflow=main_workflow_config
        // .card.to_str()`), not this workflow's.
        assert!(msg.contains("workflow=id=main,name=main-wf"), "{msg}");
    }

    #[tokio::test]
    async fn create_workflow_session_wires_envs_config_managers_and_spec() {
        // workflow.py:707-733: envs inherited, abilities auto-completed, the
        // config registered under the card id, stream-writer manager + tracer
        // installed, actor manager built.
        let mut wf = linear_workflow(EchoComponent::invoker(json!({"x": 1})));
        let outer = outer_session();
        outer.config().set_envs(&HashMap::from([(
            WORKFLOW_EXECUTE_TIMEOUT.to_string(),
            json!(30),
        )]));

        let ws = wf
            .create_workflow_session(outer.clone(), Some(vec![StreamMode::Output]))
            .expect("create session");
        assert_eq!(ws.main_workflow_id(), "linear");
        // The caller's session id is carried over (Python:
        // `session_id=session.get_session_id()`).
        assert_eq!(ws.session_id(), "outer");
        // Envs inherited.
        assert_eq!(
            ws.config().get_env(WORKFLOW_EXECUTE_TIMEOUT),
            Some(json!(30))
        );
        // The config is registered under the card id.
        let cfg = ws
            .config()
            .get_workflow_config("linear")
            .expect("registered under the card id");
        assert_eq!(cfg["card"]["name"], json!("linear-wf"));
        // Manager wiring.
        assert!(ws.actor_manager().is_some());
        assert!(ws.stream_writer_manager_arc().is_some());
        assert!(ws.tracer_arc().is_some());
        // Abilities auto-completed before the manager was built: `end` keeps
        // its INVOKE (set_end_comp), and the topology rules are consistent.
        let spec = wf
            .internal()
            .config()
            .spec
            .as_ref()
            .expect("spec materialized");
        assert!(spec.comp_configs["end"]
            .abilities
            .contains(&ComponentAbility::Invoke));
    }

    #[tokio::test]
    async fn execute_with_timeout_maps_expiry_to_the_execution_timeout_status() {
        // workflow.py:654-693: a positive timeout arms the clock; expiry is
        // WORKFLOW_EXECUTION_TIMEOUT.
        let slow = async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok::<u32, BaseError>(1)
        };
        let err = execute_with_timeout(slow, Some(0.001))
            .await
            .err()
            .expect("must time out");
        assert_eq!(err.code(), StatusCode::WorkflowExecutionTimeout.code());
        assert!(
            err.to_string()
                .contains("workflow execution exceeded time limit of 0.001"),
            "{err}"
        );

        // A non-positive timeout is "no timeout" (Python: `if timeout and
        // timeout > 0`).
        let ok = execute_with_timeout(async { Ok::<u32, BaseError>(2) }, Some(-1.0))
            .await
            .expect("no timeout");
        assert_eq!(ok, 2);
        // And `None` (no env set) runs the task directly.
        let ok = execute_with_timeout(async { Ok::<u32, BaseError>(3) }, None)
            .await
            .expect("no timeout");
        assert_eq!(ok, 3);
    }

    // ---- mock nodes (tests/unit_tests/core/workflow/mock_nodes.py) ----

    /// The identity pass-through shared by `mock_nodes.py`'s `MockStartNode`,
    /// `MockEndNode` and `Node1` — all three override `invoke` with
    /// `return inputs`. Their Python bases (`Start`/`End`) arrive with the
    /// component library (C31/C32); nothing in these tests needs more than an
    /// `[INVOKE]`-ability composable (the same default the engine applies to a
    /// spec-less registration).
    #[derive(Clone)]
    struct IdentityNode;

    #[async_trait::async_trait]
    impl ComponentExecutable for IdentityNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }
    }

    impl ComponentComposable for IdentityNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `start -> a`, `start`/`a`/`end` all registered (`a -> end` is left to
    /// each test) — the `test_workflow.py:1171/1200` setup, whose mocks are
    /// three identity nodes.
    fn identity_workflow() -> Workflow {
        let node = IdentityNode;
        let mut wf = Workflow::new(WorkflowCard::default());
        wf.set_start_comp("start", &node, None, None, None)
            .expect("set start");
        wf.add_workflow_comp("a", &node, AddWorkflowCompArgs::default())
            .expect("add a");
        wf.set_end_comp("end", &node, None, None, None, None, None, None)
            .expect("set end");
        wf
    }

    /// Stand-in for Python's carrier `create_workflow_session()`
    /// (`session/workflow.py:50`) — the port has no carrier type (module
    /// divergences), so a bare [`WorkflowSession`] with a fresh UUID
    /// (Python `str(uuid.uuid4())`) carries the only surface the invoke paths
    /// read.
    fn create_workflow_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    /// `create_workflow_session(session_id=...)` — the same carrier keyed to a
    /// caller-chosen id, which is what makes two consecutive runs share a
    /// checkpoint (the in-memory checkpointer's stores are keyed by it).
    fn create_workflow_session_with_id(session_id: &str) -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(session_id),
            None,
            None,
        ))
    }

    // -----------------------------------------------------------------------
    // test_workflow_with_interrupt.py — the checkpoint/interaction fixtures
    // (tests/unit_tests/core/workflow/mock_nodes.py:108-160)
    // -----------------------------------------------------------------------

    /// `mock_nodes.py:108` `MockStartNode4Cp` — a `Start` that counts its runs
    /// and seeds the global `"a"` exactly once. A second run of the same node
    /// raises `"value is not None"`, which is how Python's cases assert that a
    /// resumed workflow does **not** re-run the start node.
    #[derive(Clone)]
    struct StartNode4Cp {
        runtime: Arc<AtomicUsize>,
    }

    impl StartNode4Cp {
        fn new() -> Self {
            Self {
                runtime: Arc::new(AtomicUsize::new(0)),
            }
        }
        fn runtime(&self) -> usize {
            self.runtime.load(Ordering::Acquire)
        }
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for StartNode4Cp {
        async fn invoke(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            self.runtime.fetch_add(1, Ordering::AcqRel);
            // Python `if value is not None: raise Exception("value is not None")`
            // — a projection that produced a null still counts as "not None"
            // only when the key is absent, so nullness is the test.
            if session
                .get_global_state(&json!("a"))
                .is_some_and(|v| !v.is_null())
            {
                return Err(build_error(StatusCode::Error, "value is not None"));
            }
            let mut update = Map::new();
            update.insert("a".to_string(), json!(10));
            session.update_global_state(update);
            Ok(inputs)
        }
    }

    impl ComponentComposable for StartNode4Cp {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:151` `InteractiveNode4Cp` — two `session.interact` calls,
    /// returning the second. The first call is the one that suspends the graph
    /// (Python's `GraphInterrupt` escaping `_run_executable`).
    #[derive(Clone)]
    struct InteractiveNode4Cp;

    #[async_trait::async_trait]
    impl ComponentExecutable for InteractiveNode4Cp {
        async fn invoke(
            &self,
            _inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            session
                .interact(json!("Please enter any key"))
                .map_err(|error| BaseError::from(&error))?;
            session
                .interact(json!("Please enter any key"))
                .map_err(|error| BaseError::from(&error))
        }
    }

    impl ComponentComposable for InteractiveNode4Cp {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:162` `InteractiveNode4StreamCp` — one `interact`, then the
    /// answer re-emitted as a stream frame: Python
    /// `write_stream(OutputSchema(type="output", index=0, payload=(node_id,
    /// result)))`, a **tuple** payload (the port's `json!([node_id, result])`).
    /// The node's default ability is `INVOKE` — `write_stream` is legal there
    /// (unlike `interact` in a stream-only ability), it just needs the output
    /// writer the streaming session installs.
    #[derive(Clone)]
    struct InteractiveNode4StreamCp {
        node_id: String,
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for InteractiveNode4StreamCp {
        async fn invoke(
            &self,
            _inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let result = session
                .interact(json!("Please enter any key"))
                .map_err(|error| BaseError::from(&error))?;
            session.write_stream(OutputSchema::new(
                "output",
                0,
                json!([self.node_id, result.clone()]),
            ))?;
            Ok(result)
        }
    }

    impl ComponentComposable for InteractiveNode4StreamCp {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:172` `InteractiveNode4Collect` — the same `interact` as
    /// [`InteractiveNode4Cp`], but reached through the `COLLECT` ability.
    /// Python's `Session.interact` guards on `self._stream_mode`
    /// (`node.py:43-46`) and raises `COMP_SESSION_INTERACT_ERROR`, which is what
    /// `test_collect_node_interactive_workflow` asserts; the port's guard is the
    /// same `NodeSessionApi` flag (see `component.rs`'s
    /// `collect`/`transform` → mode `true`).
    #[derive(Clone)]
    struct InteractiveNode4Collect;

    #[async_trait::async_trait]
    impl ComponentExecutable for InteractiveNode4Collect {
        async fn collect(
            &self,
            _inputs: crate::graph::executable::InputValue,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            session
                .interact(json!("Please enter any key"))
                .map_err(|error| BaseError::from(&error))
        }
    }

    impl ComponentComposable for InteractiveNode4Collect {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:308` `MockStreamNode` — `stream` yields its inputs
    /// verbatim (one frame). The upstream half of the STREAM → COLLECT pair
    /// `test_collect_node_interactive_workflow` builds.
    #[derive(Clone)]
    struct MockStreamNode;

    /// `mock_nodes.py:274` `CommonNode` — identity on `invoke`, and a `stream`
    /// that yields that same value once. Used for both the start node and the
    /// branch target in `test_workflow_with_branch` (`:745`), and as the end
    /// node there too (Python's `MockStartNode`/`MockEndNode` are both
    /// identity components).
    #[derive(Clone)]
    struct CommonNode;

    #[async_trait::async_trait]
    impl ComponentExecutable for CommonNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }

        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let frames: Vec<Result<Value, BaseError>> = vec![Ok(inputs)];
            Ok(Box::pin(futures::stream::iter(frames)))
        }
    }

    impl ComponentComposable for CommonNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:81` `StreamNode` — emits each of `datas` as a **custom**
    /// stream frame and then returns its inputs unchanged.
    ///
    /// Python paces the frames with a 5 ms `asyncio.sleep` so a live consumer
    /// can interleave (its own comment notes the pacing is never asserted on,
    /// only the chunks and their order). The Rust test collects chunks in the
    /// sink inside the same task, so emission order already *is* the delivery
    /// order and the sleep would only slow the suite down.
    #[derive(Clone)]
    struct StreamNode {
        datas: Vec<Value>,
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for StreamNode {
        async fn invoke(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            for data in &self.datas {
                let frame = data.as_object().cloned().unwrap_or_default();
                session.write_custom_stream(frame)?;
            }
            Ok(inputs)
        }
    }

    impl ComponentComposable for StreamNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:182` `StreamCompNode` — batch in, **stream out**: for
    /// each `i` in `1..=2` it yields `{"value": i * inputs["value"]}`.
    ///
    /// Python's `None` input yields the bare int `1` instead; the Rust stream
    /// signature always receives a `Value`, so that branch is unreachable in
    /// the ported cases and is not reproduced (documented divergence).
    #[derive(Clone)]
    struct StreamCompNode;

    #[async_trait::async_trait]
    impl ComponentExecutable for StreamCompNode {
        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let base = inputs.get("value").and_then(Value::as_i64).unwrap_or(0);
            let frames: Vec<Value> = (1..3).map(|i| json!({"value": i * base})).collect();
            Ok(Box::pin(futures::stream::iter(
                frames.into_iter().map(Ok::<_, BaseError>),
            )))
        }
    }

    impl ComponentComposable for StreamCompNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:196` `CollectCompNode` — **stream in**, batch out: it
    /// drains the `value` leaf of its stream input, sums the chunks (skipping
    /// `None`) and returns `{"value": sum}`.
    #[derive(Clone)]
    struct CollectCompNode;

    #[async_trait::async_trait]
    impl ComponentExecutable for CollectCompNode {
        async fn collect(
            &self,
            inputs: InputValue,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let InputValue::Map(mut leaves) = inputs else {
                return Ok(json!({"value": 0}));
            };
            let Some(InputValue::Stream(mut source)) = leaves.remove("value") else {
                return Ok(json!({"value": 0}));
            };
            let mut result = 0i64;
            while let Some(item) = futures::StreamExt::next(&mut source).await {
                let chunk = item?;
                // The chunk is the raw `${a.value}` extraction — a JSON number
                // here; Python's `value is None: continue` guard maps to the
                // skipped arm.
                if let Some(n) = chunk.as_i64() {
                    result += n;
                }
            }
            Ok(json!({"value": result}))
        }
    }

    impl ComponentComposable for CollectCompNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:222` `TransformCompNode` — **stream in, stream out**: it
    /// re-wraps every chunk of its `value` leaf as `{"value": chunk}`.
    ///
    /// Python's `try/except` around the per-chunk `yield` is a no-op guard
    /// (nothing inside the `try` can raise) and its outer `except: raise`
    /// simply propagates — both are type-excluded in the Rust port.
    #[derive(Clone)]
    struct TransformCompNode;

    #[async_trait::async_trait]
    impl ComponentExecutable for TransformCompNode {
        async fn transform(
            &self,
            inputs: InputValue,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            // The fixture only ever sees the stream-map shape the engine
            // builds, so the two "not a map" / "no value leaf" arms are
            // unreachable; they return an execution error rather than
            // panicking (no-panic rule).
            let InputValue::Map(mut leaves) = inputs else {
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentExecutionError,
                    "",
                    &[("reason", json!("transform inputs must be a map"))],
                ));
            };
            let Some(InputValue::Stream(source)) = leaves.remove("value") else {
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentExecutionError,
                    "",
                    &[("reason", json!("transform inputs need a 'value' stream"))],
                ));
            };
            Ok(Box::pin(futures::StreamExt::map(source, |item| {
                item.map(|chunk| json!({"value": chunk}))
            })))
        }
    }

    impl ComponentComposable for TransformCompNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:324` `ComputeComponent2` (executor at `:332`) — the four-
    /// ability test component: `a + b` computed as a batch (`invoke`) or
    /// announced field-by-field (`stream`), with a `collect` that sums the
    /// `result` leaves of its stream inputs and a `transform` that re-emits
    /// every stream leaf as one-key frames.
    ///
    /// Faithful to Python:
    /// - `invoke` → `{"result": int(a) + int(b)}`.
    /// - `stream` → the **scalar** arm only: `{"a": a}`, `{"op": "+"}`,
    ///   `{"b": b}`, `{"result": a + b}`. Python's list arm (iterate `inputs.a`,
    ///   emitting `b`/`op` first) is exercised by other cases and is left out
    ///   until they are ported.
    /// - `collect` → Python's `_iter_collect_field` with the `data_key ==
    ///   "result"` filter: only `result` leaves contribute, a non-map leaf is
    ///   treated as `result`; returns `{"result_collect": sum}`.
    /// - `transform` → Python's `_iter_transform_field`: each leaf's chunks
    ///   become one-key frames (`{data_key: chunk}`, or `{source_key: chunk}`
    ///   for a non-map leaf).
    ///
    /// Divergence (documented): Python runs the per-leaf collectors as
    /// concurrent tasks and yields in `asyncio.as_completed` order; the Rust
    /// fixture drains the leaves sequentially and emits their frames in
    /// declaration order. With single-chunk leaves — every ported case so far —
    /// the two orders coincide.
    #[derive(Clone)]
    struct ComputeComponent2;

    #[async_trait::async_trait]
    impl ComponentExecutable for ComputeComponent2 {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let a = inputs.get("a").and_then(Value::as_i64).unwrap_or(0);
            let b = inputs.get("b").and_then(Value::as_i64).unwrap_or(0);
            Ok(json!({"result": a + b}))
        }

        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let a = inputs.get("a").and_then(Value::as_i64).unwrap_or(0);
            let b = inputs.get("b").and_then(Value::as_i64).unwrap_or(0);
            let frames = vec![
                json!({"a": a}),
                json!({"op": "+"}),
                json!({"b": b}),
                json!({"result": a + b}),
            ];
            Ok(Box::pin(futures::stream::iter(
                frames.into_iter().map(Ok::<_, BaseError>),
            )))
        }

        async fn collect(
            &self,
            inputs: InputValue,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let InputValue::Map(leaves) = inputs else {
                return Ok(json!({"result_collect": 0}));
            };
            let mut total = 0i64;
            let mut iter = leaves.into_iter();
            while let Some((_source_key, obj)) = iter.next() {
                match obj {
                    InputValue::Map(inner) => {
                        let mut inner = inner.into_iter();
                        while let Some((data_key, leaf)) = inner.next() {
                            if data_key == "result" {
                                if let InputValue::Stream(mut source) = leaf {
                                    while let Some(item) =
                                        futures::StreamExt::next(&mut source).await
                                    {
                                        if let Some(n) = item?.as_i64() {
                                            total += n;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    InputValue::Stream(mut source) => {
                        while let Some(item) = futures::StreamExt::next(&mut source).await {
                            if let Some(n) = item?.as_i64() {
                                total += n;
                            }
                        }
                    }
                    InputValue::Value(_) | InputValue::Array(_) => {}
                }
            }
            Ok(json!({"result_collect": total}))
        }

        async fn transform(
            &self,
            inputs: InputValue,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let InputValue::Map(leaves) = inputs else {
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentExecutionError,
                    "",
                    &[("reason", json!("transform inputs must be a map"))],
                ));
            };
            let mut frames: Vec<Value> = Vec::new();
            let mut iter = leaves.into_iter();
            while let Some((source_key, obj)) = iter.next() {
                match obj {
                    InputValue::Map(inner) => {
                        let mut inner = inner.into_iter();
                        while let Some((data_key, leaf)) = inner.next() {
                            if let InputValue::Stream(mut source) = leaf {
                                while let Some(item) = futures::StreamExt::next(&mut source).await {
                                    let mut frame = serde_json::Map::new();
                                    frame.insert(data_key.clone(), item?);
                                    frames.push(Value::Object(frame));
                                }
                            }
                        }
                    }
                    InputValue::Stream(mut source) => {
                        while let Some(item) = futures::StreamExt::next(&mut source).await {
                            let mut frame = serde_json::Map::new();
                            frame.insert(source_key.clone(), item?);
                            frames.push(Value::Object(frame));
                        }
                    }
                    InputValue::Value(_) | InputValue::Array(_) => {}
                }
            }
            Ok(Box::pin(futures::stream::iter(
                frames.into_iter().map(Ok::<_, BaseError>),
            )))
        }
    }

    impl ComponentComposable for ComputeComponent2 {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:287` `AddTenNode` — `{"result": source + 10}`. Python's
    /// `check_map` arm (an assertion helper) is not exercised by
    /// `test_workflow_with_branch`, so the port keeps only the arithmetic.
    #[derive(Clone)]
    struct AddTenNode;

    #[async_trait::async_trait]
    impl ComponentExecutable for AddTenNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let source = inputs.get("source").and_then(Value::as_i64).unwrap_or(0);
            Ok(json!({"result": source + 10}))
        }
    }

    impl ComponentComposable for AddTenNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:136` `AddTenNode4Cp` — `{"result": source + 10}`, but it
    /// raises `"inner error: <source>"` on every *other* call: the flag flips
    /// to `false` when it raises and back to `true` when it returns, so a
    /// resume finds the same node ready to succeed and the run after that
    /// finds it ready to raise again. That alternation is what walks
    /// `test_workflow_with_loop`'s `user_var` 1 → 11 → 21 → 31 across four
    /// invokes.
    #[derive(Clone)]
    struct AddTenNode4Cp {
        node_id: String,
        raise_exception: Arc<AtomicBool>,
    }

    impl AddTenNode4Cp {
        fn new(node_id: &str) -> Self {
            Self {
                node_id: node_id.to_string(),
                raise_exception: Arc::new(AtomicBool::new(true)),
            }
        }
    }

    /// Python's `str()` for the JSON scalars a loop variable can hold — the
    /// `"inner error: " + str(inputs["source"])` half of the mock above.
    fn python_str(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for AddTenNode4Cp {
        async fn invoke(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let source = inputs.get("source").cloned().unwrap_or(Value::Null);
            if self.raise_exception.swap(false, Ordering::AcqRel) {
                // Python raises a plain `Exception("inner error: <source>")`;
                // the vertex's generic-`Exception` arm wraps it into
                // `WORKFLOW_COMPONENT_EXECUTION_ERROR` naming the component and
                // its workflow (vertex.py:223-233) — the same documented
                // divergence as `Node4Cp` above.
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentExecutionError,
                    "",
                    &[
                        ("comp", json!(self.node_id)),
                        ("ability", json!("invoke")),
                        (
                            "reason",
                            json!(format!("inner error: {}", python_str(&source))),
                        ),
                        ("workflow", json!(session.workflow_id())),
                    ],
                ));
            }
            self.raise_exception.store(true, Ordering::Release);
            Ok(json!({"result": source.as_i64().unwrap_or(0) + 10}))
        }
    }

    impl ComponentComposable for AddTenNode4Cp {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for MockStreamNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }

        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let frames: Vec<Result<Value, BaseError>> = vec![Ok(inputs)];
            Ok(Box::pin(futures::stream::iter(frames)))
        }
    }

    impl ComponentComposable for MockStreamNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:126` `Node4Cp` — counts its runs and raises `"value < 20"`
    /// whenever the seeded global `"a"` is below 20. `StartNode4Cp` sets `a` to
    /// 10, so this node always raises; the mock exists to drive the
    /// error→save→resume path.
    #[derive(Clone)]
    struct Node4Cp {
        node_id: String,
        runtime: Arc<AtomicUsize>,
    }

    impl Node4Cp {
        fn new(node_id: &str) -> Self {
            Self {
                node_id: node_id.to_string(),
                runtime: Arc::new(AtomicUsize::new(0)),
            }
        }
        fn runtime(&self) -> usize {
            self.runtime.load(Ordering::Acquire)
        }
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for Node4Cp {
        async fn invoke(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            self.runtime.fetch_add(1, Ordering::AcqRel);
            let value = session.get_global_state(&json!("a")).unwrap_or(Value::Null);
            if value.as_i64().unwrap_or(0) < 20 {
                // Python raises a plain `Exception("value < 20")`, which the
                // vertex's generic-`Exception` arm wraps into
                // `WORKFLOW_COMPONENT_EXECUTION_ERROR` (vertex.py:223-233).
                // Rust `on_invoke` cannot raise a foreign exception, so the
                // mock stands in with exactly that wrapped error — the
                // documented divergence (vertex.rs module docs). The workflow
                // name is read off the session (`NodeSession.get_workflow_id`)
                // rather than pinned, which is what lets the same mock run
                // *inside a sub-workflow* and still name the graph Python
                // would name (`test_workflow_with_interrupt.py:132`).
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentExecutionError,
                    "",
                    &[
                        ("comp", json!(self.node_id)),
                        ("ability", json!("invoke")),
                        ("reason", json!("value < 20")),
                        ("workflow", json!(session.workflow_id())),
                    ],
                ));
            }
            Ok(inputs)
        }
    }

    impl ComponentComposable for Node4Cp {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// One INTERACTION chunk — Python spells it
    /// `OutputSchema(type=INTERACTION, index=idx, payload=InteractionOutput(
    /// id=node_id, value="Please enter any key"))`. The `id` is the node whose
    /// `interact` wrote it (the suspended run's own node id), so the
    /// single-node fixtures below pin it to `"a"` and the concurrent case
    /// pairs one per suspended node.
    fn interaction_event(node_id: &str, index: u32) -> Value {
        json!({
            "type": INTERACTION,
            "index": index,
            "payload": {"id": node_id, "value": "Please enter any key"},
        })
    }

    /// The suspended-run result of the single-interactive-node fixtures:
    /// `[OutputSchema(type=INTERACTION, index=idx, payload=InteractionOutput(
    /// id="a", value="Please enter any key"))]` — the INTERACTION chunk `a`'s
    /// `interact` wrote before interrupting.
    fn interaction_chunk(index: u32) -> Value {
        json!([interaction_event("a", index)])
    }

    /// Python's `sorted(res.result, key=lambda x: x.payload.id)` — the
    /// concurrent cases compare a multi-node interaction result
    /// order-insensitively (the two nodes race in one super-step, so which
    /// chunk the engine emits first is not part of the contract).
    fn sorted_by_interaction_id(value: &Value) -> Vec<Value> {
        let mut items: Vec<Value> = value.as_array().cloned().unwrap_or_default();
        items.sort_by_key(|item| {
            item.get("payload")
                .and_then(|p| p.get("id"))
                .and_then(|id| id.as_str())
                .unwrap_or("")
                .to_string()
        });
        items
    }

    /// The `start -> a -> end` graph `test_simple_interactive_workflow` builds
    /// (`test_workflow_with_interrupt.py:573-588`): `start` seeds the global,
    /// `a` is the interactive node, `end` is the identity `MockEndNode`.
    fn interactive_workflow<A: ComponentComposable>(
        start: &StartNode4Cp,
        interactive: &A,
    ) -> Workflow {
        interactive_workflow_with(
            start,
            interactive,
            "test_simple_interactive_workflow",
            json!({"result": "${a.aa}"}),
        )
    }

    /// The same graph with the card id and the end component's `inputs_schema`
    /// spelled out. The resume-family cases in `test_workflow_with_interrupt.py`
    /// vary both: `:780`/`:824` keep `${a.aa}` (the interaction answer bound to
    /// `a`), while `:873`/`:921`/`:970` project the whole `a` output with
    /// `${a}` — the case whose third invoke returns the raw payload verbatim.
    fn interactive_workflow_with<A: ComponentComposable>(
        start: &StartNode4Cp,
        interactive: &A,
        card_id: &str,
        end_schema: Value,
    ) -> Workflow {
        let mut wf = Workflow::new(WorkflowCard {
            id: card_id.to_string(),
            ..Default::default()
        });
        wf.set_start_comp(
            "start",
            start,
            Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        wf.add_workflow_comp(
            "a",
            interactive,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        wf.set_end_comp(
            "end",
            &IdentityNode,
            Some(end_schema),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        wf.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        wf
    }

    /// The `start -> a -> end` graph `test_simple_workflow` builds
    /// (`test_workflow_with_interrupt.py:115-136` `create_simple_workflow`):
    /// same wiring as [`interactive_workflow`] but `a` is a plain [`Node4Cp`]
    /// that raises instead of suspending. The card id is `simple_workflow`,
    /// which the error message carries.
    fn simple_checkpoint_workflow(start: &StartNode4Cp, node: &Node4Cp) -> Workflow {
        let mut wf = Workflow::new(WorkflowCard {
            id: "simple_workflow".to_string(),
            ..Default::default()
        });
        wf.set_start_comp(
            "start",
            start,
            Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        wf.add_workflow_comp(
            "a",
            node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        wf.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        wf.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        wf
    }

    #[tokio::test]
    async fn simple_interactive_workflow_suspends_on_interact() {
        // test_workflow_with_interrupt.py:568 test_simple_interactive_workflow,
        // first invoke (1:1 with lines 592-597): `a` asks for input with
        // nothing queued, so the graph suspends and `invoke` reports
        // `INPUT_REQUIRED` carrying the INTERACTION chunk `{a, "Please enter
        // any key"}` at index 0.
        //
        // This is the port of Python's `except GraphInterrupt: raise`
        // (vertex.py:206-212) — the component's ability returns a `BaseError`
        // (the C14 signature) with the `GraphInterrupt` as its cause, and
        // `GraphError::from` lifts it back onto the engine's interrupt channel.
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));
        assert_eq!(start.runtime(), 1);
    }

    #[tokio::test]
    async fn simple_interactive_workflow_resumes_and_interrupts_again() {
        // test_workflow_with_interrupt.py:568 test_simple_interactive_workflow,
        // resume half (lines 598-608): the caller answers `a`'s first interact
        // (`user_input.update(interaction_id, {"aa": "any key"})`), the second
        // invoke resumes the checkpointed workflow — the start node is NOT
        // re-run (`start_node.runtime == 1`) — `a` consumes the queued answer
        // and its *second* `interact` suspends again, this time at index 1.
        //
        // This is the C42 path: `recover` restores the state blob, the resumed
        // `InteractiveInput` is routed onto `a`'s per-node queue, and the
        // pending-node retry restarts only `a`.
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);

        // `interaction_id = res.result[0].payload.id` == "a".
        let mut user_input = InteractiveInput::new();
        user_input
            .update("a", json!({"aa": "any key"}))
            .expect("update a");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(1));
        assert_eq!(start.runtime(), 1);
    }

    #[tokio::test]
    async fn plain_reinvoke_on_lingering_checkpoint_is_rejected() {
        // Python `InMemoryCheckpointer.pre_workflow_execute` (inmemory.py:44-73)
        // resumes the checkpoint ONLY for an `InteractiveInput`; every other
        // input on a session whose checkpoint lingers takes the
        // "force-clear-or-error" branch. The graph call site gates on the wire
        // shape (the `isinstance` stand-in), so a plain inputs dict re-invoke
        // errors rather than silently re-running the workflow.
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);

        let err = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("plain re-invoke must be rejected");
        assert_eq!(
            err.status(),
            StatusCode::CheckpointerPreWorkflowExecutionError
        );
    }

    #[tokio::test]
    async fn simple_workflow_errors_then_resumes_without_rerunning_start() {
        // test_workflow_with_interrupt.py:88 test_simple_workflow.
        //
        // First invoke: plain inputs, `a` raises, `invoke` reports
        // `WORKFLOW_COMPONENT_EXECUTION_ERROR` naming the component, the
        // reason and the workflow.
        let start = StartNode4Cp::new();
        let node = Node4Cp::new("a");
        let mut wf = simple_checkpoint_workflow(&start, &node);
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let err = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("a raises");
        assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
        let msg = err.to_string();
        assert!(
            msg.contains("component 'a' execute 'invoke' error"),
            "{msg}"
        );
        assert!(msg.contains("reason='value < 20'"), "{msg}");
        assert!(msg.contains("workflow='simple_workflow'"), "{msg}");
        assert_eq!(start.runtime(), 1);
        assert_eq!(node.runtime(), 1);

        // Second: a *fresh* workflow object (its own counters) re-invoked with
        // an empty `InteractiveInput` on the same session id. The checkpoint
        // restores the executed-node bookkeeping, so `start` is NOT re-run
        // (`start2.runtime == 0`) while `a` runs again (`node2.runtime == 1`)
        // and raises the same error.
        let start2 = StartNode4Cp::new();
        let node2 = Node4Cp::new("a");
        let mut wf2 = simple_checkpoint_workflow(&start2, &node2);
        let err = wf2
            .invoke(
                InteractiveInput::new().to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("a raises again");
        assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
        assert_eq!(start2.runtime(), 0);
        assert_eq!(node2.runtime(), 1);
    }

    #[tokio::test]
    async fn interactive_workflow_resumes_from_raw_inputs_then_completes() {
        // test_workflow_with_interrupt.py:780 test_simple_interactive_workflow_
        // raw_input — three invokes on one session id. `InteractiveInput({...})`
        // binds its argument to `raw_inputs` (the constructor's sole parameter
        // IS the raw payload, `interactive_input.py:20-30`), so `recover` takes
        // the *workflow partition* branch (`inmemory.py:475-478`) instead of
        // appending to a node queue, and `WorkflowInteraction` then picks the
        // value up as its `default_input` when the node first interacts.
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            "test_simple_interactive_workflow_raw_input",
            json!({"result": "${a.aa}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));

        let user_input = InteractiveInput::from_raw(json!({"aa": "any key"})).expect("raw input");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(1));
        assert_eq!(start.runtime(), 1);

        // Third invoke: the raw payload rides the workflow partition, but the
        // suspended run also wrote the node's queue back into its own partition
        // (Java `initInteractiveInputs`), so the resumed node sees the value
        // twice and its second `interact` returns instead of interrupting.
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": "any key"}));
    }

    #[tokio::test]
    async fn interactive_workflow_rejects_update_on_a_raw_inputs_envelope() {
        // test_workflow_with_interrupt.py:824 test_simple_interactive_workflow_
        // both_raw_input_update — same three-invoke flow as `:780`, preceded by
        // the envelope's own guard: once `raw_inputs` is set, binding a node id
        // is `INTERACTION_INPUT_INVALID` (`interactive_input.py:32-33`), so the
        // raw payload stays the node-independent answer. (The guard is on
        // [`InteractiveInput::update`]; the test lives here because the Python
        // case asserts it mid-flow, before the resumes.)
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            "test_simple_interactive_workflow_both_raw_input_update",
            json!({"result": "${a.aa}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));

        let mut user_input =
            InteractiveInput::from_raw(json!({"aa": "any key"})).expect("raw input");
        let err = user_input
            .update("a", json!({"aa": "abc"}))
            .err()
            .expect("binding a node id on a raw-inputs envelope must be rejected");
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);

        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(1));
        assert_eq!(start.runtime(), 1);

        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": "any key"}));
    }

    #[tokio::test]
    async fn interactive_workflow_completes_on_empty_list_or_string_raw_inputs() {
        // test_workflow_with_interrupt.py:873 test_simple_interactive_workflow_
        // raw_inputs_empty_str_list. An empty list and an empty string are both
        // *present* raw inputs (`is not None`), so they take the workflow-
        // partition branch and are delivered verbatim — the `end` component
        // projects the whole `a` output (`${a}`), so the result is the empty
        // payload itself. Python's `default_input is not None` gate keeps them
        // as a one-element queue holding the empty value, not an empty queue.
        let card_id = "test_simple_interactive_workflow_raw_inputs_empty_str_list";
        for raw_inputs in [json!([]), json!("")] {
            let start = StartNode4Cp::new();
            let mut wf = interactive_workflow_with(
                &start,
                &InteractiveNode4Cp,
                card_id,
                json!({"result": "${a}"}),
            );
            let session_id = uuid::Uuid::new_v4().simple().to_string();

            let out = wf
                .invoke(
                    json!({"inputs": {"a": 1, "b": "haha"}}),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .expect("first invoke");
            assert_eq!(out.state, WorkflowExecutionState::InputRequired);
            assert_eq!(out.result, interaction_chunk(0));

            let user_input = InteractiveInput::from_raw(raw_inputs.clone()).expect("raw input");
            let out = wf
                .invoke(
                    user_input.to_value(),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .expect("resume invoke");
            assert_eq!(out.state, WorkflowExecutionState::InputRequired);
            assert_eq!(out.result, interaction_chunk(1));
            assert_eq!(start.runtime(), 1);

            let out = wf
                .invoke(
                    user_input.to_value(),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .expect("second resume");
            assert_eq!(out.state, WorkflowExecutionState::Completed);
            assert_eq!(out.result, json!({"result": raw_inputs}));
        }
    }

    #[tokio::test]
    async fn interactive_workflow_completes_on_empty_list_or_string_user_inputs() {
        // test_workflow_with_interrupt.py:921 test_simple_interactive_workflow_
        // update_empty_str_list — the mirror case: the empty payload is bound to
        // the node id instead of being raw, so `recover` appends it to `a`'s
        // queue. The third invoke then sees two queued entries (one restored
        // from the checkpoint, one appended by this resume) and completes.
        let card_id = "test_simple_interactive_workflow_update_empty_str_list";
        for raw_inputs in [json!([]), json!("")] {
            let start = StartNode4Cp::new();
            let mut wf = interactive_workflow_with(
                &start,
                &InteractiveNode4Cp,
                card_id,
                json!({"result": "${a}"}),
            );
            let session_id = uuid::Uuid::new_v4().simple().to_string();

            let out = wf
                .invoke(
                    json!({"inputs": {"a": 1, "b": "haha"}}),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .expect("first invoke");
            assert_eq!(out.state, WorkflowExecutionState::InputRequired);
            assert_eq!(out.result, interaction_chunk(0));

            let mut user_input = InteractiveInput::new();
            user_input
                .update("a", raw_inputs.clone())
                .expect("empty payloads are not null");
            let out = wf
                .invoke(
                    user_input.to_value(),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .expect("resume invoke");
            assert_eq!(out.state, WorkflowExecutionState::InputRequired);
            assert_eq!(out.result, interaction_chunk(1));
            assert_eq!(start.runtime(), 1);

            let out = wf
                .invoke(
                    user_input.to_value(),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .expect("second resume");
            assert_eq!(out.state, WorkflowExecutionState::Completed);
            assert_eq!(out.result, json!({"result": raw_inputs}));
        }
    }

    #[tokio::test]
    async fn interactive_workflow_with_an_empty_envelope_stays_input_required() {
        // test_workflow_with_interrupt.py:970 test_simple_interactive_workflow_
        // none. `InteractiveInput()` carries neither raw inputs nor node-bound
        // entries, so `recover` restores the workflow but feeds the node
        // nothing: `a`'s first `interact` interrupts again, at index 0 both
        // times (the interaction cache keeps its cursor per run, and a run that
        // never consumed anything starts over).
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            "test_simple_interactive_workflow_none",
            json!({"result": "${a}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));

        let user_input = InteractiveInput::new();
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));
        assert_eq!(start.runtime(), 1);

        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));
    }

    /// `create_workflow_session(session_id=..., envs={...})` — the same carrier
    /// with config envs planted on it. `test_workflow_with_interrupt.py:1157`
    /// uses it for `FORCE_DEL_WORKFLOW_STATE_KEY`, which
    /// `pre_workflow_execute` reads to clear a lingering checkpoint instead of
    /// erroring (`inmemory.py:48-60`).
    fn create_workflow_session_with_envs(
        session_id: &str,
        envs: &[(&str, Value)],
    ) -> Arc<dyn BaseSession> {
        let session: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            None,
            None,
            Some(session_id),
            None,
            None,
        ));
        for (key, value) in envs {
            session.config().set_env(key, value.clone());
        }
        session
    }

    #[tokio::test]
    async fn interactive_workflow_checkpointer_tracks_both_channels_until_completion() {
        // test_workflow_with_interrupt.py:1018 test_simple_interactive_workflow_
        // checkpointer — the three-invoke flow from `:568`, with the
        // checkpointer's own surface asserted at each stop: the graph store
        // holds a snapshot while the run is suspended and both channels are gone
        // once the workflow completes (`post_workflow_execute` clears them).
        let workflow_id = "test_simple_interactive_workflow_checkpointer";
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            workflow_id,
            json!({"result": "${a.aa}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();
        let cp = get_default_checkpointer();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));
        let store = cp
            .graph_store()
            .expect("default checkpointer has a graph store");
        assert!(
            store.get(&session_id, workflow_id).is_some(),
            "a suspended run keeps its graph snapshot"
        );
        assert!(cp.session_exists(&session_id).await.expect("exists"));

        let mut user_input = InteractiveInput::new();
        user_input
            .update("a", json!({"aa": "any key"}))
            .expect("update a");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(1));
        assert_eq!(start.runtime(), 1);
        assert!(store.get(&session_id, workflow_id).is_some());
        assert!(cp.session_exists(&session_id).await.expect("exists"));

        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": "any key"}));
        // Completed -> the checkpoint is dropped from both channels.
        assert!(store.get(&session_id, workflow_id).is_none());
        assert!(!cp.session_exists(&session_id).await.expect("exists"));
    }

    #[tokio::test]
    async fn interactive_workflow_checkpointer_release_clears_both_channels() {
        // test_workflow_with_interrupt.py:1080 test_simple_interactive_workflow_
        // checkpointer_manual_release — a suspended run holds both channels, and
        // `release(session_id)` (Java `Checkpointer.release`) wipes the graph
        // snapshot and the state map together, without completing the workflow.
        let workflow_id = "test_simple_interactive_workflow_checkpointer";
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            workflow_id,
            json!({"result": "${a.aa}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();
        let cp = get_default_checkpointer();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        let store = cp
            .graph_store()
            .expect("default checkpointer has a graph store");
        assert!(store.get(&session_id, workflow_id).is_some());
        assert!(cp.session_exists(&session_id).await.expect("exists"));

        cp.release(&session_id).await.expect("release");
        assert!(store.get(&session_id, workflow_id).is_none());
        assert!(!cp.session_exists(&session_id).await.expect("exists"));
    }

    #[tokio::test]
    async fn plain_reinvoke_with_force_delete_restarts_from_the_start_node() {
        // test_workflow_with_interrupt.py:1124 test_simple_interactive_workflow_
        // clear_checkpointer — the counterpart of
        // `plain_reinvoke_on_lingering_checkpoint_is_rejected`: the same plain
        // re-invoke, but the carrier carries `FORCE_DEL_WORKFLOW_STATE_KEY=true`,
        // so `pre_workflow_execute` takes the force-clear branch instead of
        // erroring. The checkpoint is dropped, so the workflow genuinely starts
        // over — `start_node.runtime == 2`, and the run suspends at index 0
        // again.
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(start.runtime(), 1);

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_envs(
                    &session_id,
                    &[(FORCE_DEL_WORKFLOW_STATE_KEY, json!(true))],
                ),
                None,
            )
            .await
            .expect("force-delete re-invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));
        assert_eq!(start.runtime(), 2);
    }

    #[tokio::test]
    async fn invoke_reports_edge_nodes_that_were_never_registered() {
        // test_workflow.py:1171 test_auto_complete_abilities_detects_
        // unregistered_edge_nodes: the DFX check runs during invoke. Python
        // injects the bad edge by mutating the private `spec.edges` ("to
        // bypass add_connection validation"); Rust's `add_connection` performs
        // the same checks Python's does — none of them about registration — so
        // a plain add produces the same spec.
        let mut wf = identity_workflow();
        wf.add_connection(EdgeSource::Single("a".to_string()), "unregistered_node")
            .expect("add_connection does not validate registration");
        let err = wf
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .err()
            .expect("invoke must reject the dangling edge");
        let msg = err.to_string();
        assert!(msg.contains("unregistered_node"), "{msg}");
        // "Should show registered components".
        assert!(msg.contains("start"), "{msg}");
        assert!(msg.contains("end"), "{msg}");
    }

    #[tokio::test]
    async fn invoke_validates_unregistered_edge_nodes_on_both_ends() {
        // test_workflow.py:1200 test_invoke_validates_unregistered_edge_nodes,
        // 1:1 — unknown target, unknown source, then the same graph wired
        // correctly runs.
        let mut flow1 = identity_workflow();
        flow1
            .add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        flow1
            .add_connection(EdgeSource::Single("a".to_string()), "unknown_target")
            .expect("no validation at add_connection time");
        let err = flow1
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .err()
            .expect("unknown target must be rejected");
        let msg = err.to_string();
        assert!(msg.contains("unknown_target"), "{msg}");
        assert!(msg.contains("start"), "{msg}");

        let mut flow2 = identity_workflow();
        flow2
            .add_connection(EdgeSource::Single("unknown_source".to_string()), "a")
            .expect("no validation at add_connection time");
        flow2
            .add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        let err = flow2
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .err()
            .expect("unknown source must be rejected");
        assert!(err.to_string().contains("unknown_source"), "{err}");

        // Python: `result = await flow3.invoke(...); assert result is not None`.
        let mut flow3 = identity_workflow();
        flow3
            .add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        flow3
            .add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        let out = flow3
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .expect("valid connections still run");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
    }

    // -----------------------------------------------------------------------
    // test_workflow.py:95 — the identity-mock basics
    // -----------------------------------------------------------------------

    /// `test_workflow.py:95 test_simple_workflow` — the two smallest shapes in
    /// the file, both over the identity mocks (`MockStartNode` / `Node1` /
    /// `MockEndNode` → [`IdentityNode`], `mock_nodes.py:32-55`).
    ///
    /// The chain (`start -> a -> end`) pins what a start node's
    /// `inputs_schema` *is*: `{"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]}`
    /// fed `{"a": 1, "b": "haha"}` yields `{"a": 1, "b": "haha", "c": 1,
    /// "d": [1, 2, 3]}` — the literals `c`/`d` pass through untouched — and one
    /// single-key hop (`{"aa": "${start.a}", "ac": "${start.c}"}`) is enough to
    /// carry it on to `end`'s `{"result": "${a.aa}"}`, so only `aa` survives.
    ///
    /// The second is the file's only "two parallel identity nodes onto one end
    /// node" case: both `a1` and `a2` hang off `start`, and `end` is a fan-in
    /// over `{"b1": "${a1.value}", "b2": "${a2.value}"}`.
    #[tokio::test]
    async fn simple_workflow_chain_and_fan_in() {
        let node = IdentityNode;

        // flow1: start -> a -> end.
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &node,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.set_end_comp(
            "end",
            &node,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");

        let out = flow
            .invoke(
                json!({"a": 1, "b": "haha"}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("invoke flow1");
        assert_eq!(out.result, json!({"result": 1}));

        // flow2: start -> (a1 | a2) -> end.
        let mut flow2 = Workflow::new(WorkflowCard::default());
        flow2
            .set_start_comp(
                "start",
                &node,
                Some(json!({"a1": "${a1}", "a2": "${a2}"})),
                None,
                None,
            )
            .expect("set start");
        for (id, source) in [("a1", "${start.a1}"), ("a2", "${start.a2}")] {
            flow2
                .add_workflow_comp(
                    id,
                    &node,
                    AddWorkflowCompArgs {
                        inputs_schema: Some(json!({"value": source})),
                        ..Default::default()
                    },
                )
                .expect("add fan-out node");
        }
        flow2
            .set_end_comp(
                "end",
                &node,
                Some(json!({"b1": "${a1.value}", "b2": "${a2.value}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("set end");
        for (source, target) in [
            ("start", "a1"),
            ("start", "a2"),
            ("a1", "end"),
            ("a2", "end"),
        ] {
            flow2
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow2
            .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
            .await
            .expect("invoke flow2");
        assert_eq!(out.result, json!({"b1": 1, "b2": 2}));
    }

    // -----------------------------------------------------------------------
    // test_workflow.py:189 — wait_for_all semantics
    // -----------------------------------------------------------------------

    /// `mock_nodes.py:60` `CountNode` — counts its own runs and returns
    /// `{"count": n}`. The count *is* the assertion for the `wait_for_all`
    /// case: a fan-in that fires once reports 1, one that re-fires per parent
    /// reports more. Python's `self.node_id` is only ever read inside a
    /// `logger.info`, so the port drops the field.
    #[derive(Clone)]
    struct CountNode {
        times: Arc<AtomicUsize>,
    }

    impl CountNode {
        fn new() -> Self {
            Self {
                times: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for CountNode {
        async fn invoke(
            &self,
            _inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let count = self.times.fetch_add(1, Ordering::AcqRel) + 1;
            Ok(json!({"count": count}))
        }
    }

    impl ComponentComposable for CountNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py:71` `SlowNode` — sleeps `_wait` seconds, then passes its
    /// inputs through. The sleep is what makes the `wait_for_all` case
    /// observable: it holds `a1` pending long enough for `b`/`c`/`d` to
    /// complete first, so `collect` sees its parents arrive in two waves.
    #[derive(Clone)]
    struct SlowNode {
        wait: std::time::Duration,
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for SlowNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            tokio::time::sleep(self.wait).await;
            Ok(inputs)
        }
    }

    impl ComponentComposable for SlowNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `test_workflow.py:189 test_workflow_with_wait_for_all` — the same graph
    /// run twice, once per `wait_for_all` value:
    ///
    /// ```text
    /// start -> a -> a1(SlowNode, 1s)  ┐
    ///          b                      ├─> collect(CountNode) -> end
    ///          c                      │
    ///          d                      ┘
    /// ```
    ///
    /// `collect` is a four-way fan-in with no declared `inputs_schema`, so its
    /// own output is the only thing it reports: how many times it ran.
    /// `wait_for_all=true` gates it on all four parents → one run → `1`;
    /// `false` lets each parent fire it → `a1`'s one-second sleep splits the
    /// arrivals into two waves → `2`. Both end at `end`'s
    /// `{"result": "${collect.count}"}`.
    ///
    /// Python feeds `start` a **callable** `inputs_schema`
    /// (`start_input_transformer`, `test_workflow.py:196-199`) whose body is
    /// exactly `state.get({"a": "${a}", "b": "${b}", "c": "${c}",
    /// "d": "${d}"})`. The port spells that same dict out literally: the
    /// transformer branch of `pre_invoke` is unrepresentable through a
    /// `serde_json::Value` (`graph/vertex.rs:1064-1079`, module docs), and for
    /// this callable the two forms resolve identically.
    #[tokio::test]
    async fn workflow_with_wait_for_all_gates_the_fan_in_node() {
        let identity = IdentityNode;
        for wait_for_all in [true, false] {
            let mut flow = Workflow::new(WorkflowCard::default());
            flow.set_start_comp(
                "start",
                &identity,
                Some(json!({"a": "${a}", "b": "${b}", "c": "${c}", "d": "${d}"})),
                None,
                None,
            )
            .expect("set start");
            for id in ["a", "b", "c", "d"] {
                flow.add_workflow_comp(
                    id,
                    &identity,
                    AddWorkflowCompArgs {
                        inputs_schema: Some(json!({id: format!("${{start.{id}}}")})),
                        ..Default::default()
                    },
                )
                .expect("add start child");
            }
            flow.add_workflow_comp(
                "a1",
                &SlowNode {
                    wait: std::time::Duration::from_secs(1),
                },
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"a": "${a.a}"})),
                    ..Default::default()
                },
            )
            .expect("add a1");
            flow.add_workflow_comp(
                "collect",
                &CountNode::new(),
                AddWorkflowCompArgs {
                    wait_for_all: Some(wait_for_all),
                    ..Default::default()
                },
            )
            .expect("add collect");
            flow.set_end_comp(
                "end",
                &identity,
                Some(json!({"result": "${collect.count}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("set end");
            for (source, target) in [
                ("start", "a"),
                ("start", "b"),
                ("start", "c"),
                ("start", "d"),
                ("a", "a1"),
                ("a1", "collect"),
                ("b", "collect"),
                ("c", "collect"),
                ("d", "collect"),
                ("collect", "end"),
            ] {
                flow.add_connection(EdgeSource::Single(source.to_string()), target)
                    .expect("connection");
            }

            let out = flow
                .invoke(
                    json!({"a": 1, "b": 2, "c": 3, "d": 4}),
                    create_workflow_session(),
                    None,
                )
                .await
                .expect("invoke");
            assert_eq!(
                out.result,
                json!({"result": if wait_for_all { 1 } else { 2 }}),
                "wait_for_all={wait_for_all}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // test_workflow.py:135/167 — the conditional-edge pair
    //
    // Both cases run on Python's `MockStartNode` / `Node1` / `MockEndNode`
    // (`mock_nodes.py:32-55`), which are all "inputs in, inputs out" — the
    // port of that trio is [`IdentityNode`] (`Start` is the same passthrough,
    // but `End` is **not** an identity: it renders a template and drops
    // nulls, while these cases assert a null survives into the result).
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn simple_workflow_with_condition_routes_on_the_session() {
        // test_workflow.py:135 test_simple_workflow_with_condition, 1:1:
        // `start -> (a | b) -> end`, the router choosing by what `start`
        // produced. Python's `router(session)` reads
        // `session.get_global_state("start.a")`; [`SessionFnSelector`] is the
        // port of the `_workflow.py:280-285` wrapper that hands a plain
        // callable the workflow's session.
        let node = IdentityNode;
        let mut wf = Workflow::new(WorkflowCard::default());
        wf.set_start_comp(
            "start",
            &node,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        wf.add_conditional_connection(
            "start",
            Arc::new(SessionFnSelector::new(|session: &dyn BaseSession| {
                // Python's `val is not None`: a projected-but-absent `${a}`
                // lands in the state as a null, so presence is not the test —
                // nullness is.
                let fed = |path: &str| {
                    session
                        .state()
                        .get_global(&json!(path))
                        .is_some_and(|value| !value.is_null())
                };
                if fed("start.a") {
                    vec!["a".to_string()]
                } else if fed("start.b") {
                    vec!["b".to_string()]
                } else {
                    vec!["a".to_string()]
                }
            })),
        )
        .expect("add conditional connection");
        wf.add_workflow_comp(
            "a",
            &node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        wf.add_workflow_comp(
            "b",
            &node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add b");
        wf.set_end_comp(
            "end",
            &node,
            Some(json!({"result1": "${a.a}", "result2": "${b.b}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        wf.add_connection(EdgeSource::Single("b".to_string()), "end")
            .expect("b -> end");

        // Python's two runs: the router picks the branch `start` actually fed.
        let out = wf
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .expect("invoke with a");
        assert_eq!(out.result, json!({"result1": 1, "result2": null}));

        let out = wf
            .invoke(json!({"b": "haha"}), create_workflow_session(), None)
            .await
            .expect("invoke with b");
        assert_eq!(out.result, json!({"result1": null, "result2": "haha"}));
    }

    #[tokio::test]
    async fn simple_workflow_with_branch_condition_routes_on_expressions() {
        // test_workflow.py:167 test_simple_workflow_with_branch_condition,
        // 1:1 — the same graph, wired with a `BranchRouter` whose conditions
        // are expression strings. Its `select` evaluates the expressions
        // against the session (`branch_router.py:83-90`), and Python fills
        // that session at `add_conditional_connection` time
        // (`_workflow.py:273` `router.set_session(self._session)`) — the
        // hand-off the graph compile now performs (see
        // `Selector::set_session`).
        let node = IdentityNode;
        let router = BranchRouter::new(false);
        router
            .add_branch(
                BranchCondition::Expression("${start.a} is not None".into()),
                "a",
                None,
            )
            .expect("branch a");
        router
            .add_branch(
                BranchCondition::Expression("${start.b} is not None".into()),
                "b",
                None,
            )
            .expect("branch b");

        let mut wf = Workflow::new(WorkflowCard::default());
        wf.set_start_comp(
            "start",
            &node,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        wf.add_conditional_connection("start", Arc::new(router))
            .expect("add conditional connection");
        wf.add_workflow_comp(
            "a",
            &node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        wf.add_workflow_comp(
            "b",
            &node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add b");
        wf.set_end_comp(
            "end",
            &node,
            Some(json!({"result1": "${a.a}", "result2": "${b.b}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        wf.add_connection(EdgeSource::Single("b".to_string()), "end")
            .expect("b -> end");

        let out = wf
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .expect("invoke with a");
        assert_eq!(out.result, json!({"result1": 1, "result2": null}));

        let out = wf
            .invoke(json!({"b": "haha"}), create_workflow_session(), None)
            .await
            .expect("invoke with b");
        assert_eq!(out.result, json!({"result1": null, "result2": "haha"}));
    }

    // -----------------------------------------------------------------------
    // test_workflow_with_interrupt.py — interaction under the other run
    // shapes (concurrent super-step / streaming façade / non-interactive
    // ability).
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn sub_workflow_component_error_then_resume_keeps_the_inner_start_from_rerunning() {
        // test_workflow_with_interrupt.py:132 test_workflow_comp — the error →
        // checkpoint → resume path across a **sub-workflow** boundary. The
        // outer graph is `start -> a(sub) -> end`, and the sub-workflow (card
        // id `test_workflow_comp`) is `a1 -> a2 -> a3` where `a1` is the
        // counting [`StartNode4Cp`] and `a2` the always-raising [`Node4Cp`].
        //
        // Both invokes fail; what the case pins is *whose* error survives
        // (Python: `WORKFLOW_COMPONENT_EXECUTION_ERROR` naming `a2` and the
        // SUB workflow id — the outer vertex re-raises a typed `BaseError`
        // untouched, only the raw `StatusCode::Error` stand-in gets wrapped,
        // `pregel/engine.rs:331-339`) and that the nested resume finds the sub
        // graph's checkpoint: `a1` does NOT re-run (`runtime == 1`) while `a2`
        // does (`runtime == 2`).
        let sub_start = StartNode4Cp::new();
        let sub_node = Node4Cp::new("a2");
        let mut subflow = Workflow::new(WorkflowCard {
            id: "test_workflow_comp".to_string(),
            ..Default::default()
        });
        subflow
            .set_start_comp(
                "a1",
                &sub_start,
                Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
                None,
                None,
            )
            .expect("sub start");
        subflow
            .add_workflow_comp(
                "a2",
                &sub_node,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                    ..Default::default()
                },
            )
            .expect("sub a2");
        subflow
            .set_end_comp(
                "a3",
                &IdentityNode,
                Some(json!({"result": "${a.aa}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("sub end");
        subflow
            .add_connection(EdgeSource::Single("a1".to_string()), "a2")
            .expect("a1 -> a2");
        subflow
            .add_connection(EdgeSource::Single("a2".to_string()), "a3")
            .expect("a2 -> a3");

        let sub_comp = SubWorkflowComponent::new(subflow, false);
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &sub_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");

        let session_id = uuid::Uuid::new_v4().simple().to_string();
        let err = flow
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("a2 raises");
        assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
        let msg = err.to_string();
        assert!(
            msg.contains("component 'a2' execute 'invoke' error"),
            "{msg}"
        );
        assert!(msg.contains("reason='value < 20'"), "{msg}");
        assert!(msg.contains("workflow='test_workflow_comp'"), "{msg}");
        assert_eq!(sub_start.runtime(), 1);
        assert_eq!(sub_node.runtime(), 1);

        // Python sleeps 0.1s here (the checkpoint write is asynchronous); the
        // port's checkpointing is synchronous, so the resume ordering is
        // already established by the time `invoke` returns.
        let err = flow
            .invoke(
                InteractiveInput::new().to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("a2 raises again");
        assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
        let msg = err.to_string();
        assert!(msg.contains("reason='value < 20'"), "{msg}");
        assert_eq!(sub_start.runtime(), 1);
        assert_eq!(sub_node.runtime(), 2);
    }

    #[tokio::test]
    async fn concurrent_interactive_nodes_suspend_and_resume_in_one_super_step() {
        // test_workflow_with_interrupt.py:687 test_simple_concurrent_
        // interactive_workflow — `start` fans out into TWO interactive nodes
        // in the same super-step, so one run yields one INTERACTION chunk per
        // suspended node. Python compares order-insensitively
        // (`sorted(..., key=lambda x: x.payload.id)`), reproduced by
        // [`sorted_by_interaction_id`].
        let start = StartNode4Cp::new();
        let mut wf = Workflow::new(WorkflowCard {
            id: "test_simple_concurrent_interactive_workflow".to_string(),
            ..Default::default()
        });
        wf.set_start_comp(
            "start",
            &start,
            Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        for node_id in ["a", "b"] {
            wf.add_workflow_comp(
                node_id,
                &InteractiveNode4Cp,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                    ..Default::default()
                },
            )
            .expect("add interactive node");
        }
        wf.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": ["${a.aa}", "${b.aa}"]})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        for (src, dst) in [("start", "a"), ("start", "b"), ("a", "end"), ("b", "end")] {
            wf.add_connection(EdgeSource::Single(src.to_string()), dst)
                .expect("connection");
        }
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(
            sorted_by_interaction_id(&out.result),
            sorted_by_interaction_id(&json!([
                interaction_event("a", 0),
                interaction_event("b", 0),
            ]))
        );

        // Both nodes resume off the one envelope and both interrupt again, on
        // their SECOND `interact` — index 1.
        let mut user_input = InteractiveInput::new();
        user_input
            .update("a", json!({"aa": "any key a"}))
            .expect("update a");
        user_input
            .update("b", json!({"aa": "any key b"}))
            .expect("update b");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(
            sorted_by_interaction_id(&out.result),
            sorted_by_interaction_id(&json!([
                interaction_event("a", 1),
                interaction_event("b", 1),
            ]))
        );
        assert_eq!(start.runtime(), 1);

        let mut user_input = InteractiveInput::new();
        user_input
            .update("a", json!({"aa": "any key a"}))
            .expect("update a");
        user_input
            .update("b", json!({"aa": "any key b"}))
            .expect("update b");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": ["any key a", "any key b"]}));
    }

    #[tokio::test]
    async fn streaming_interactive_workflow_emits_the_interaction_then_the_output_frame() {
        // test_workflow_with_interrupt.py:610 test_simple_stream_interactive_
        // workflow — the same suspension, observed through `stream`. The first
        // run hands out the INTERACTION frame (the node's `interact` before it
        // interrupts); the resumed run is asked for `[OUTPUT]` only and hands
        // out the frame the node wrote after its answer.
        let mut wf = Workflow::new(WorkflowCard {
            id: "test_simple_stream_interactive_workflow".to_string(),
            ..Default::default()
        });
        let start = StartNode4Cp::new();
        wf.set_start_comp(
            "start",
            &start,
            Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        let interactive = InteractiveNode4StreamCp {
            node_id: "a".to_string(),
        };
        wf.add_workflow_comp(
            "a",
            &interactive,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        wf.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        wf.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        wf.stream(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
            None,
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("first stream");
        let first = chunks.lock().expect("lock").clone();
        let interaction = first
            .iter()
            .find(|chunk| chunk.type_ == INTERACTION)
            .expect("the suspended run yields an INTERACTION frame");
        assert_eq!(interaction.payload["id"], json!("a"));
        assert_eq!(interaction.payload["value"], json!("Please enter any key"));

        let mut user_input = InteractiveInput::new();
        user_input
            .update("a", json!({"aa": "any key"}))
            .expect("update a");
        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        wf.stream(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
            Some(vec![StreamMode::Output]),
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("resume stream");
        let resumed = chunks.lock().expect("lock").clone();
        let output = resumed
            .iter()
            .find(|chunk| chunk.type_ == "output")
            .expect("the resumed run yields the node's output frame");
        assert_eq!(output.payload[0], json!("a"));
        assert_eq!(output.payload[1], json!({"aa": "any key"}));
        assert_eq!(start.runtime(), 1);
    }

    #[tokio::test]
    async fn interact_in_a_collect_ability_is_rejected() {
        // test_workflow_with_interrupt.py:654 test_collect_node_interactive_
        // workflow — `b` consumes `a`'s stream through the COLLECT ability, and
        // COLLECT is one of the two abilities Python calls "streaming process"
        // (`node.py:43-46`): `interact` there raises
        // `COMP_SESSION_INTERACT_ERROR` (111005) instead of suspending. The
        // engine re-raises it untouched — only the raw `StatusCode::Error`
        // stand-in gets wrapped (`pregel/engine.rs:331-339`).
        let node = IdentityNode;
        let mut wf = Workflow::new(WorkflowCard::default());
        wf.set_start_comp(
            "start",
            &node,
            Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        wf.add_workflow_comp(
            "a",
            &MockStreamNode,
            AddWorkflowCompArgs {
                wait_for_all: Some(true),
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                ..Default::default()
            },
        )
        .expect("add a");
        wf.add_workflow_comp(
            "b",
            &InteractiveNode4Collect,
            AddWorkflowCompArgs {
                wait_for_all: Some(true),
                inputs_schema: Some(json!({"aa1": "${a.aa}", "ac1": "${a.ac}"})),
                stream_inputs_schema: Some(json!({"aa": "${a.aa}", "ac": "${a.ac}"})),
                comp_ability: Some(vec![ComponentAbility::Collect]),
                ..Default::default()
            },
        )
        .expect("add b");
        wf.set_end_comp(
            "end",
            &node,
            Some(json!({"result": "${b.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        wf.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start -> a");
        wf.add_stream_connection("a", "b").expect("a =stream> b");
        wf.add_connection(EdgeSource::Single("b".to_string()), "end")
            .expect("b -> end");

        let error = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session(),
                None,
            )
            .await
            .expect_err("collect cannot interact");
        assert_eq!(error.status(), StatusCode::CompSessionInteractError);
    }

    // -----------------------------------------------------------------------
    // test_workflow_with_interrupt.py — branch routing over a streamed run.
    // -----------------------------------------------------------------------

    /// Run a workflow through `stream` and collect every chunk, mirroring
    /// Python's `async for chunk in flow.stream(...)` in the branch case.
    async fn stream_chunks(wf: &mut Workflow, inputs: Value) -> Vec<OutputSchema> {
        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        wf.stream(
            inputs,
            create_workflow_session(),
            None,
            None,
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream");
        let collected = chunks.lock().expect("lock").clone();
        collected
    }

    #[tokio::test]
    async fn branch_component_stream_route_takes_the_add_ten_arm_or_the_identity_arm() {
        // test_workflow_with_interrupt.py:745 test_workflow_with_branch — two
        // streamed runs of the same graph, the branch component picking the
        // target from the *input* (`${a}`):
        //
        // - `{"a": 2}`  → `${a} <= 10` → `b` (`AddTenNode`) → end sees `b.result
        //   == 12`.
        // - `{"a": 15}` → `${a} > 10`  → `a` (`CommonNode`) → end sees
        //   `a.result == 15`.
        //
        // Python asserts on EVERY `OutputSchema` chunk (`chuck.payload.get(...)
        // == …`); the port asserts the same over the collected chunks.
        let mut flow = Workflow::new(WorkflowCard {
            id: "test_workflow_with_branch".to_string(),
            ..Default::default()
        });
        flow.set_start_comp("start", &CommonNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "end",
            &CommonNode,
            Some(json!({"a": "${a.result}", "b": "${b.result}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");

        let sw = BranchComponent::new();
        sw.add_branch(
            BranchCondition::Expression("${a} <= 10".into()),
            vec!["b"],
            Some("1"),
        )
        .expect("branch 1");
        sw.add_branch(
            BranchCondition::Expression("${a} > 10".into()),
            vec!["a"],
            Some("2"),
        )
        .expect("branch 2");
        flow.add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
            .expect("add sw");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"result": "${a}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${a}"})),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_connection(EdgeSource::Single("start".to_string()), "sw")
            .expect("start -> sw");
        flow.add_connection(EdgeSource::Single("a".to_string()), "end")
            .expect("a -> end");
        flow.add_connection(EdgeSource::Single("b".to_string()), "end")
            .expect("b -> end");

        // Python's loop skips the `TraceSchema` chunks (its `isinstance`
        // branch only prints them); the port filters on the same framing
        // (`StreamMode::Trace.mode()` is the `type` a trace frame carries).
        let chunks = stream_chunks(&mut flow, json!({"a": 2})).await;
        let outputs: Vec<&OutputSchema> = chunks
            .iter()
            .filter(|chunk| chunk.type_ != StreamMode::Trace.mode())
            .collect();
        assert!(
            !outputs.is_empty(),
            "the run yields at least one output chunk"
        );
        for chunk in outputs {
            assert_eq!(chunk.payload.get("b"), Some(&json!(12)), "{chunk:?}");
        }

        let chunks = stream_chunks(&mut flow, json!({"a": 15})).await;
        let outputs: Vec<&OutputSchema> = chunks
            .iter()
            .filter(|chunk| chunk.type_ != StreamMode::Trace.mode())
            .collect();
        assert!(
            !outputs.is_empty(),
            "the run yields at least one output chunk"
        );
        for chunk in outputs {
            assert_eq!(chunk.payload.get("a"), Some(&json!(15)), "{chunk:?}");
        }
    }

    /// `test_workflow.py:231 test_workflow_with_branch` — the **batch twin** of
    /// the streamed case above: the same `start -> sw -> {a | b} -> end` graph
    /// and the same branch conditions, run through `invoke` and asserted on
    /// `result.result[...]` rather than on individual `OutputSchema` chunks.
    ///
    /// The two Python tests differ only in that (`test_workflow.py:231-256`
    /// takes `Workflow()`'s default card where `test_workflow_with_interrupt.py:745`
    /// names it, and one awaits `invoke` while the other iterates `stream`).
    /// That is exactly what this pair pins: the branch component picks its
    /// target from the input (`${a}`) identically on both faces.
    #[tokio::test]
    async fn workflow_with_branch_routes_the_same_on_the_invoke_face() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("start", &CommonNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "end",
            &CommonNode,
            Some(json!({"a": "${a.result}", "b": "${b.result}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");

        let sw = BranchComponent::new();
        sw.add_branch(
            BranchCondition::Expression("${a} <= 10".into()),
            vec!["b"],
            Some("1"),
        )
        .expect("branch 1");
        sw.add_branch(
            BranchCondition::Expression("${a} > 10".into()),
            vec!["a"],
            Some("2"),
        )
        .expect("branch 2");
        flow.add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
            .expect("add sw");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"result": "${a}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${a}"})),
                ..Default::default()
            },
        )
        .expect("add b");
        for (source, target) in [("start", "sw"), ("a", "end"), ("b", "end")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        // The two arms, indexed exactly as Python does (`result.result["b"]`).
        let out = flow
            .invoke(json!({"a": 2}), create_workflow_session(), None)
            .await
            .expect("invoke with a=2");
        assert_eq!(out.result["b"], json!(12));

        let out = flow
            .invoke(json!({"a": 15}), create_workflow_session(), None)
            .await
            .expect("invoke with a=15");
        assert_eq!(out.result["a"], json!(15));
    }

    // -----------------------------------------------------------------------
    // test_workflow_with_interrupt.py — the loop family nested in a
    // checkpointed workflow. Python reaches the loop **directly** through
    // `AdvancedLoopComponent` (`:189` / `:268`), so the port wires the same
    // component into the outer graph instead of going through the declarative
    // `LoopComponent` wrapper.
    // -----------------------------------------------------------------------

    /// Python's `AdvancedLoopComponent` is a `ComponentComposable` whose
    /// default `to_executable` returns `self` — the class *is* an `Executable`
    /// (`loop_comp.py:339`). The Rust [`AdvancedLoopComponent`] hands out
    /// `Arc<Self>` from its constructor and implements [`Executable`] directly,
    /// so there is no `ComponentComposable` impl that could clone an `Arc` out
    /// of a bare `&self`; this one-field adapter reproduces exactly what
    /// Python's default does (hand the graph the same shared instance).
    struct AdvancedLoopHandle(Arc<AdvancedLoopComponent>);

    impl ComponentComposable for AdvancedLoopHandle {
        fn to_executable(&self) -> Arc<dyn Executable> {
            self.0.clone()
        }
    }

    /// `test_workflow_with_interrupt.py:189` `test_workflow_with_loop` — the
    /// error → checkpoint → resume path through a **loop body**:
    ///
    /// ```text
    /// s -> a -> l(1 -> 2 -> 3) -> b -> e
    /// ```
    ///
    /// `l` is an [`AdvancedLoopComponent`] over the group
    /// `1: AddTenNode("${l.item}") -> 2: AddTenNode4Cp("${l.user_var}") ->
    /// 3: LoopSetVariable("${l.user_var}" = "${2.result}")`, driven by
    /// `ArrayCondition({"item": "${a.array}"})` over `input_array`, with the
    /// output callback publishing `{results, user_var}` and the intermediate
    /// callback seeding `user_var` from the loop node's `input_number`.
    ///
    /// Seven invokes on one session: because `2` raises on every other call and
    /// the loop body is its own pregel graph, each failing invoke checkpoints
    /// *inside* the body (node `1` does not re-run) and the next one continues
    /// from there. That walks `user_var` 1 → 11 → 21 → 31 for `[1, 2, 3]`, then
    /// 2 → 12 → 22 for the second cycle `[4, 5]` / `input_number=2`.
    #[tokio::test]
    async fn workflow_with_loop_resumes_the_body_from_its_nested_checkpoint() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode4Cp::new("2"),
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group.start_comp("1").expect("start 1");
        group.end_comp("3").expect("end 3");
        group
            .add_connection(EdgeSource::Single("1".to_string()), "2")
            .expect("1 -> 2");
        group
            .add_connection(EdgeSource::Single("2".to_string()), "3")
            .expect("2 -> 3");

        let loop_comp = AdvancedLoopComponent::new(
            Arc::new(group),
            Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
            Vec::new(),
            vec![
                Arc::new(OutputCallback::new(
                    json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
                )),
                Arc::new(IntermediateLoopVarCallback::new(
                    json!({"user_var": "${input_number}"}),
                )),
            ],
        )
        .expect("advanced loop");

        let mut flow = Workflow::new(WorkflowCard {
            id: "test_workflow_with_loop".to_string(),
            ..Default::default()
        });
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"array": "${input_array}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &AdvancedLoopHandle(loop_comp),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input_number": "${input_number}"})),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        // Python's four assertions all read the same shape: the workflow error
        // names the body node `2` and starts `workflow='` with the loop's
        // enclosing workflow (the tail is deliberately left unpinned upstream).
        let assert_inner_error = |err: BaseError, reason: &str| {
            assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
            let msg = err.to_string();
            assert!(
                msg.contains(&format!(
                    "component '2' execute 'invoke' error, reason='inner error: {reason}', \
                     workflow='"
                )),
                "{msg}"
            );
        };

        let session_id = uuid::Uuid::new_v4().simple().to_string();
        let err = flow
            .invoke(
                json!({"input_array": [1, 2, 3], "input_number": 1}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("2 raises");
        assert_inner_error(err, "1");

        for reason in ["11", "21"] {
            let err = flow
                .invoke(
                    InteractiveInput::new().to_value(),
                    create_workflow_session_with_id(&session_id),
                    None,
                )
                .await
                .err()
                .expect("2 raises again");
            assert_inner_error(err, reason);
        }

        let out = flow
            .invoke(
                InteractiveInput::new().to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [11, 12, 13], "user_var": 31})
        );

        // The second cycle restarts the array with fresh inputs on the same
        // session: `[4, 5]` with `input_number=2` walks 2 → 12 → 22.
        let err = flow
            .invoke(
                json!({"input_array": [4, 5], "input_number": 2}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("2 raises");
        assert_inner_error(err, "2");

        let err = flow
            .invoke(
                InteractiveInput::new().to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("2 raises again");
        assert_inner_error(err, "12");

        let out = flow
            .invoke(
                InteractiveInput::new().to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [14, 15], "user_var": 22})
        );
    }

    /// The outer graph shared by `test_workflow_with_loop_interactive` (`:268`)
    /// and `test_workflow_with_loop_comp_interactive` (`:417`):
    /// `s -> a -> l -> b -> e`, `s`/`e`/`a`/`b` identity (`MockStartNode` /
    /// `MockEndNode` / `CommonNode`), with the loop component and its
    /// `inputs_schema` supplied by the caller — Python builds the same `l`
    /// node twice, once from a raw `AdvancedLoopComponent` and once from the
    /// declarative `LoopComponent`.
    fn loop_interactive_workflow(
        card_id: &str,
        loop_comp: &dyn ComponentComposable,
        loop_args: AddWorkflowCompArgs,
    ) -> Workflow {
        let mut flow = Workflow::new(WorkflowCard {
            id: card_id.to_string(),
            ..Default::default()
        });
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"array": "${input_array}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp("l", loop_comp, loop_args)
            .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }
        flow
    }

    /// One resume payload for the loop-interactive cases — Python's
    /// `user_input = InteractiveInput(); user_input.update(interaction_id,
    /// {"aa": "any key"})`, with the id read back off the suspended result.
    fn loop_interactive_resume(interaction_id: &str) -> Value {
        let mut user_input = InteractiveInput::new();
        user_input
            .update(interaction_id, json!({"aa": "any key"}))
            .expect("update");
        user_input.to_value()
    }

    /// Drive one loop-interactive cycle the way Python's two cases do: the
    /// opening plain `invoke` yields INTERACTION index 0, then `resume_indexes`
    /// resume steps each yield the next INTERACTION, and the last resume
    /// completes the workflow with `expected`.
    ///
    /// Python asserts the whole `OutputSchema` **including** the payload id
    /// (`'l.2'` — the loop node's id, a dot, the body node's id), so the id is
    /// pinned here too rather than merely round-tripped.
    async fn drive_loop_interactive(
        flow: &mut Workflow,
        session_id: &str,
        inputs: Value,
        resume_indexes: &[u32],
        expected: Value,
    ) {
        let out = flow
            .invoke(inputs, create_workflow_session_with_id(session_id), None)
            .await
            .expect("invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(
            interaction_id_of(&out.result),
            "l.2",
            "the interaction is reported under the loop body node's dotted id"
        );
        assert_eq!(out.result, json!([interaction_event("l.2", 0)]));
        let mut interaction_id = interaction_id_of(&out.result).to_string();

        for index in resume_indexes {
            let out = flow
                .invoke(
                    loop_interactive_resume(&interaction_id),
                    create_workflow_session_with_id(session_id),
                    None,
                )
                .await
                .expect("resume");
            assert_eq!(out.state, WorkflowExecutionState::InputRequired);
            assert_eq!(out.result, json!([interaction_event("l.2", *index)]));
            interaction_id = interaction_id_of(&out.result).to_string();
        }

        let out = flow
            .invoke(
                loop_interactive_resume(&interaction_id),
                create_workflow_session_with_id(session_id),
                None,
            )
            .await
            .expect("complete");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, expected);
    }

    /// `res.result[0].payload.id` — the suspended node the caller must answer.
    fn interaction_id_of(result: &Value) -> &str {
        result[0]["payload"]["id"].as_str().expect("payload id")
    }

    /// `test_workflow_with_interrupt.py:268 test_workflow_with_loop_interactive`
    /// — the same `s -> a -> l(1 -> 2 -> 3) -> b -> e` as the C48 case, but the
    /// body's node `2` is the **interactive** [`InteractiveNode4Cp`] (two
    /// `interact` calls, so indexes 0 then 1). Reserve the loop's array of `n`
    /// items and each round therefore suspends twice, which is what Python's
    /// comment counts ("循环三次，共6个输入").
    ///
    /// The interaction is reported under `l.2` — the loop node's id, a dot, the
    /// body node's id — because the body runs inside the loop's own nested
    /// session. `user_var` lands on `None` (not the answer dict): node `2`
    /// returns the raw interaction payload `{"aa": "any key"}`, so node `3`'s
    /// `${2.result}` finds no `result` key.
    #[tokio::test]
    async fn workflow_with_loop_interactive_suspends_twice_per_round() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &InteractiveNode4Cp,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group.start_comp("1").expect("start 1");
        group.end_comp("3").expect("end 3");
        group
            .add_connection(EdgeSource::Single("1".to_string()), "2")
            .expect("1 -> 2");
        group
            .add_connection(EdgeSource::Single("2".to_string()), "3")
            .expect("2 -> 3");

        let loop_comp = AdvancedLoopComponent::new(
            Arc::new(group),
            Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
            Vec::new(),
            vec![
                Arc::new(OutputCallback::new(
                    json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
                )),
                Arc::new(IntermediateLoopVarCallback::new(
                    json!({"user_var": "${input_number}"}),
                )),
            ],
        )
        .expect("advanced loop");

        let mut flow = loop_interactive_workflow(
            "test_workflow_with_loop_interactive",
            &AdvancedLoopHandle(loop_comp),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input_number": "${input_number}"})),
                ..Default::default()
            },
        );

        let session_id = uuid::Uuid::new_v4().simple().to_string();
        drive_loop_interactive(
            &mut flow,
            &session_id,
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            &[1, 0, 1, 0, 1],
            json!({"array_result": [11, 12, 13], "user_var": null}),
        )
        .await;

        // Python's "重复执行" — the second cycle restarts the array with fresh
        // inputs on the same session: two rounds, so indexes 0,1,0,1.
        drive_loop_interactive(
            &mut flow,
            &session_id,
            json!({"input_array": [4, 5], "input_number": 2}),
            &[1, 0, 1],
            json!({"array_result": [14, 15], "user_var": null}),
        )
        .await;
    }

    /// `test_workflow_with_interrupt.py:417 test_workflow_with_loop_comp_interactive`
    /// — the same graph, session and expected outputs as the `:268` case, but
    /// the loop is built through the **declarative** [`LoopComponent`] wrapper
    /// instead of a raw [`AdvancedLoopComponent`] plus two callbacks.
    ///
    /// That moves everything the `:268` case passed as constructor arguments
    /// into the loop node's `inputs_schema`: `loop_type` / `loop_array`
    /// (→ the condition), `intermediate_var` (→ the intermediate callback) and
    /// `output_schema` (→ the output callback, as `LoopComponent::new`'s second
    /// argument). The observable behavior is identical on purpose — this is the
    /// one case in the file that pins the two construction paths against each
    /// other.
    #[tokio::test]
    async fn workflow_with_loop_comp_interactive_matches_the_advanced_form() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &InteractiveNode4Cp,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group.start_comp("1").expect("start 1");
        group.end_comp("3").expect("end 3");
        group
            .add_connection(EdgeSource::Single("1".to_string()), "2")
            .expect("1 -> 2");
        group
            .add_connection(EdgeSource::Single("2".to_string()), "3")
            .expect("2 -> 3");

        let loop_comp = LoopComponent::new(
            Arc::new(group),
            json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
        )
        .expect("loop component");

        let mut flow = loop_interactive_workflow(
            "test_workflow_with_loop_interactive",
            &loop_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "input_number": "${input_number}",
                    "loop_type": "array",
                    "loop_array": {"item": "${a.array}"},
                    "intermediate_var": {"user_var": "${input_number}"},
                })),
                ..Default::default()
            },
        );

        let session_id = uuid::Uuid::new_v4().simple().to_string();
        drive_loop_interactive(
            &mut flow,
            &session_id,
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            &[1, 0, 1, 0, 1],
            json!({"array_result": [11, 12, 13], "user_var": null}),
        )
        .await;

        drive_loop_interactive(
            &mut flow,
            &session_id,
            json!({"input_array": [4, 5], "input_number": 2}),
            &[1, 0, 1],
            json!({"array_result": [14, 15], "user_var": null}),
        )
        .await;
    }

    /// `test_workflow.py:39 test_workflow_with_loop_number_condition` — the
    /// count-driven sibling of `test_workflow_with_interrupt.py:189`, over the
    /// module-level `create_workflow()` (`test_workflow.py:63-92`):
    ///
    /// ```text
    /// s -> a -> l(1 -> 2 -> 3) -> b -> e
    /// ```
    ///
    /// Three things differ from the array-driven loop. The body's `1` reads its
    /// counter from `${l.index}` (`NumberCondition`'s round counter, 0-based)
    /// instead of `${l.item}`; the running value lives in the **rooted**
    /// intermediate variable `intermediate_loop_var.user_var`, so every
    /// reference spells the root out — including `1`'s sibling `2`, the
    /// `set_variable` target, and the output callback; and the condition is
    /// `NumberCondition("${loop_number}")`, i.e. the round count is itself a
    /// caller input.
    ///
    /// All three invokes run to `Completed`: `l.index` walks 0 → 1 → 2 (so `1`
    /// yields 10, 11, 12) while `2` accumulates `input_number + 10 * round`
    /// into `user_var` through `3`. Python's third invoke rebuilds the workflow
    /// first, so this port does too — the expected values are identical to the
    /// second invoke, the point being that a fresh graph reproduces them.
    #[tokio::test]
    async fn workflow_with_loop_number_condition_counts_rounds_and_accumulates() {
        /// `test_workflow.py:63-92` `create_workflow()`.
        fn number_loop_workflow() -> Workflow {
            let mut group = LoopGroup::new();
            group
                .add_workflow_comp(
                    "1",
                    &AddTenNode,
                    AddWorkflowCompArgs {
                        inputs_schema: Some(json!({"source": "${l.index}"})),
                        ..Default::default()
                    },
                )
                .expect("add 1");
            group
                .add_workflow_comp(
                    "2",
                    &AddTenNode,
                    AddWorkflowCompArgs {
                        inputs_schema: Some(
                            json!({"source": "${l.intermediate_loop_var.user_var}"}),
                        ),
                        ..Default::default()
                    },
                )
                .expect("add 2");
            let set_variable: Map<String, Value> = serde_json::from_value(
                json!({"${l.intermediate_loop_var.user_var}": "${2.result}"}),
            )
            .expect("mapping");
            group
                .add_workflow_comp(
                    "3",
                    &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                    AddWorkflowCompArgs::default(),
                )
                .expect("add 3");
            // Python's list form (`start_nodes(["1"])`), which *replaces* the
            // start set rather than appending to it.
            group.start_nodes(["1"]).expect("start 1");
            group.end_nodes(["3"]).expect("end 3");
            group
                .add_connection(EdgeSource::Single("1".to_string()), "2")
                .expect("1 -> 2");
            group
                .add_connection(EdgeSource::Single("2".to_string()), "3")
                .expect("2 -> 3");

            let loop_comp = AdvancedLoopComponent::new(
                Arc::new(group),
                Arc::new(NumberCondition::new(json!("${loop_number}"))),
                Vec::new(),
                vec![
                    Arc::new(OutputCallback::new(json!({
                        "results": "${1.result}",
                        "user_var": "${l.intermediate_loop_var.user_var}"
                    }))),
                    Arc::new(
                        IntermediateLoopVarCallback::new(json!({"user_var": "${input_number}"}))
                            .with_root("intermediate_loop_var"),
                    ),
                ],
            )
            .expect("advanced loop");

            let mut flow = Workflow::new(WorkflowCard {
                id: "test_workflow_with_loop_number_condition".to_string(),
                ..Default::default()
            });
            flow.set_start_comp("s", &IdentityNode, None, None, None)
                .expect("set start");
            flow.set_end_comp(
                "e",
                &IdentityNode,
                Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("set end");
            // Python registers `a` **without** an `inputs_schema`
            // (`test_workflow.py:68`) — nothing reads its output, and the port
            // must accept a spec-less registration on a non-start node too.
            flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
                .expect("add a");
            flow.add_workflow_comp(
                "b",
                &CommonNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(
                        json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                    ),
                    ..Default::default()
                },
            )
            .expect("add b");
            flow.add_workflow_comp(
                "l",
                &AdvancedLoopHandle(loop_comp),
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"input_number": "${input_number}"})),
                    ..Default::default()
                },
            )
            .expect("add l");
            for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
                flow.add_connection(EdgeSource::Single(source.to_string()), target)
                    .expect("connection");
            }
            flow
        }

        async fn run(flow: &mut Workflow, inputs: Value) -> Value {
            // Python creates a fresh session per invoke, so no checkpoint
            // carries between them.
            let out = flow
                .invoke(inputs, create_workflow_session(), None)
                .await
                .expect("loop completes");
            assert_eq!(out.state, WorkflowExecutionState::Completed);
            out.result
        }

        let mut flow = number_loop_workflow();
        assert_eq!(
            run(&mut flow, json!({"input_number": 1, "loop_number": 3})).await,
            json!({"array_result": [10, 11, 12], "user_var": 31})
        );
        assert_eq!(
            run(&mut flow, json!({"input_number": 2, "loop_number": 2})).await,
            json!({"array_result": [10, 11], "user_var": 22})
        );

        let mut rebuilt = number_loop_workflow();
        assert_eq!(
            run(&mut rebuilt, json!({"input_number": 2, "loop_number": 2})).await,
            json!({"array_result": [10, 11], "user_var": 22})
        );
    }

    /// `mock_nodes.py:287` `AddTenNode` *with* its optional `check_map`
    /// (`mock_nodes.py:299-301`): before returning `{"result": source + 10}` it
    /// asserts each checked key equals the global it names — Python's
    /// `generate_value` resolves a `"${ref}"` string through
    /// `session.get_global_state(extract_origin_key(value))`. Only the
    /// single-entry shape `{"check": "${s.a}"}` is exercised by the port, so
    /// the fixture carries the key/path pair rather than a map.
    ///
    /// The assertion is the test's own: it pins that a node **inside** a loop
    /// body can still read an **outer** node's output (`${s.a}`), which is the
    /// point of `test_workflow.py`'s `check_map` here.
    #[derive(Clone)]
    struct CheckedAddTenNode {
        key: String,
        global_path: String,
    }

    #[async_trait::async_trait]
    impl ComponentExecutable for CheckedAddTenNode {
        async fn invoke(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let expected = session
                .get_global_state(&json!(self.global_path))
                .unwrap_or(Value::Null);
            assert_eq!(
                inputs.get(&self.key).cloned().unwrap_or(Value::Null),
                expected,
                "check_map[{}] vs ${}",
                self.key,
                self.global_path
            );
            let source = inputs.get("source").and_then(Value::as_i64).unwrap_or(0);
            Ok(json!({"result": source + 10}))
        }
    }

    impl ComponentComposable for CheckedAddTenNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `test_workflow.py:260 test_workflow_with_loop` — the loop body grown to
    /// four nodes, one of which reads an **outer** node's output:
    ///
    /// ```text
    /// s -> a -> l(1 -> 2 -> 3 -> 4) -> b -> e
    /// ```
    ///
    /// Against the `test_workflow_with_interrupt.py:189` loop, three things are
    /// new. `s` carries an `inputs_schema` (`{"a": "${input_number}"}`) instead
    /// of being a bare identity, so its output is readable as `${s.a}` from
    /// *inside* the body — which is exactly what node `1`'s `check_map`
    /// (`CheckedAddTenNode`, `mock_nodes.py:287`) asserts every round, and what
    /// the intermediate callback seeds `user_var` from. The body ends on a
    /// fourth node `4: CommonNode({"index": "${l.index}"})`, whose value the
    /// output callback appends per round as `index_collect` — so the loop's
    /// outputs gain a third key, `index`, reporting the round counter.
    ///
    /// Both invokes use a **fresh session** (Python calls
    /// `create_workflow_session()` per run), so neither resumes anything:
    /// `[1, 2, 3]`/`input_number=1` → `{"array_result": [11, 12, 13],
    /// "user_var": 31, "index": [0, 1, 2]}` and `[4, 5]`/`2` →
    /// `{"array_result": [14, 15], "user_var": 22, "index": [0, 1]}`.
    #[tokio::test]
    async fn workflow_with_loop_reads_an_outer_node_and_collects_the_index() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &CheckedAddTenNode {
                    key: "check".to_string(),
                    global_path: "s.a".to_string(),
                },
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}", "check": "${s.a}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group
            .add_workflow_comp(
                "4",
                &CommonNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"index": "${l.index}"})),
                    ..Default::default()
                },
            )
            .expect("add 4");
        // Python's `start_comp("1")` / `end_comp("4")`: `str` *appends*, so
        // these are the two the port keeps.
        group.start_comp("1").expect("start 1");
        group.end_comp("4").expect("end 4");
        for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = AdvancedLoopComponent::new(
            Arc::new(group),
            Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
            Vec::new(),
            vec![
                Arc::new(OutputCallback::new(json!({
                    "results": "${1.result}",
                    "user_var": "${l.user_var}",
                    "index_collect": "${4.index}"
                }))),
                Arc::new(IntermediateLoopVarCallback::new(
                    json!({"user_var": "${s.a}"}),
                )),
            ],
        )
        .expect("advanced loop");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "s",
            &IdentityNode,
            Some(json!({"a": "${input_number}"})),
            None,
            None,
        )
        .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({
                "array_result": "${b.array_result}",
                "user_var": "${b.user_var}",
                "index": "${l.index_collect}"
            })),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"array": "${input_array}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &AdvancedLoopHandle(loop_comp),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input_number": "${input_number}"})),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_array": [1, 2, 3], "input_number": 1}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [11, 12, 13], "user_var": 31, "index": [0, 1, 2]})
        );

        let out = flow
            .invoke(
                json!({"input_array": [4, 5], "input_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [14, 15], "user_var": 22, "index": [0, 1]})
        );
    }

    /// `test_workflow.py:308 test_workflow_with_loop_component` — the
    /// **declarative twin** of the case above: same four-node body, same outer
    /// graph, same expected outputs, but the loop is a
    /// [`LoopComponent`] rather than an [`AdvancedLoopComponent`] plus two
    /// explicit callbacks.
    ///
    /// Everything the `:260` case passed as constructor arguments moves into
    /// the loop node's `inputs_schema`: `loop_type: "array"` + `loop_array:
    /// {"item": "${a.array}"}` describe the condition, `intermediate_var:
    /// {"user_var": "${s.a}"}` the intermediate callback, and the output
    /// callback's format is `LoopComponent::new`'s second argument. The second
    /// assertion below is a *fresh session* run of a different array — as in
    /// `:260`, nothing resumes.
    #[tokio::test]
    async fn workflow_with_loop_component_matches_the_advanced_form() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &CheckedAddTenNode {
                    key: "check".to_string(),
                    global_path: "s.a".to_string(),
                },
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}", "check": "${s.a}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group
            .add_workflow_comp(
                "4",
                &CommonNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"index": "${l.index}"})),
                    ..Default::default()
                },
            )
            .expect("add 4");
        group.start_comp("1").expect("start 1");
        group.end_comp("4").expect("end 4");
        for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = LoopComponent::new(
            Arc::new(group),
            json!({
                "results": "${1.result}",
                "user_var": "${l.user_var}",
                "index_collect": "${4.index}"
            }),
        )
        .expect("loop component");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "s",
            &IdentityNode,
            Some(json!({"a": "${input_number}"})),
            None,
            None,
        )
        .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({
                "array_result": "${b.array_result}",
                "user_var": "${b.user_var}",
                "index": "${l.index_collect}"
            })),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"array": "${input_array}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &loop_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "loop_type": "array",
                    "loop_array": {"item": "${a.array}"},
                    "intermediate_var": {"user_var": "${s.a}"},
                })),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_array": [1, 2, 3], "input_number": 1}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [11, 12, 13], "user_var": 31, "index": [0, 1, 2]})
        );

        let out = flow
            .invoke(
                json!({"input_array": [4, 5], "input_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [14, 15], "user_var": 22, "index": [0, 1]})
        );
    }

    /// `test_workflow.py:355 test_workflow_with_loop_component_number_condition`
    /// — the declarative twin of `:39` (the `AdvancedLoopComponent` +
    /// `NumberCondition` case), the same way the previous test twins `:260`.
    ///
    /// `loop_type: "number"` + `loop_number: "${loop_number}"` become the
    /// `NumberCondition`, and `intermediate_var: {"user_var":
    /// "${input_number}"}` the (rootless) intermediate callback. The body is
    /// the three-node `1 (${l.index}) -> 2 (${l.user_var}) -> 3
    /// (LoopSetVariable)` chain, so `1` counts rounds while `2` accumulates.
    ///
    /// Python runs the **two-round** case first and the three-round one second;
    /// both use a fresh session, so each is an independent run.
    #[tokio::test]
    async fn workflow_with_loop_component_number_condition_matches_the_advanced_form() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.index}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group.start_nodes(["1"]).expect("start 1");
        group.end_nodes(["3"]).expect("end 3");
        for (source, target) in [("1", "2"), ("2", "3")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = LoopComponent::new(
            Arc::new(group),
            json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
        )
        .expect("loop component");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
            .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &loop_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "loop_type": "number",
                    "loop_number": "${loop_number}",
                    "intermediate_var": {"user_var": "${input_number}"},
                })),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_number": 2, "loop_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [10, 11], "user_var": 22})
        );

        let out = flow
            .invoke(
                json!({"input_number": 1, "loop_number": 3}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [10, 11, 12], "user_var": 31})
        );
    }

    /// `test_workflow.py:397 test_workflow_with_loop_component_expression_condition`
    /// — the same graph, body and expected values as the number-condition test
    /// above; only the loop node's `inputs_schema` changes. `loop_type:
    /// "expression"` + `bool_expression: "(${l.index} != ${loop_number})"`
    /// replaces `loop_number` with an expression over the very same two
    /// globals, so the round count it produces has to agree: `loop_number == 2`
    /// stops after index 1, `loop_number == 3` after index 2.
    #[tokio::test]
    async fn workflow_with_loop_component_expression_condition_matches_the_advanced_form() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.index}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group.start_nodes(["1"]).expect("start 1");
        group.end_nodes(["3"]).expect("end 3");
        for (source, target) in [("1", "2"), ("2", "3")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = LoopComponent::new(
            Arc::new(group),
            json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
        )
        .expect("loop component");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
            .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &loop_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "loop_type": "expression",
                    "bool_expression": "(${l.index} != ${loop_number})",
                    "intermediate_var": {"user_var": "${input_number}"},
                })),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_number": 2, "loop_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [10, 11], "user_var": 22})
        );

        let out = flow
            .invoke(
                json!({"input_number": 1, "loop_number": 3}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [10, 11, 12], "user_var": 31})
        );
    }

    /// `test_workflow.py:439 test_workflow_with_loop_component_always_true`
    /// — the declarative `loop_type: "always_true"` form, which has no
    /// condition of its own: the loop only stops because a body node is a
    /// [`LoopBreakComponent`].
    ///
    /// The body grows two nodes past the three-node chain: `sw`, a
    /// [`BranchComponent`] routing on `${l.index} >= ${loop_number} - 1` to
    /// `4` (the break node) or on `${l.index} < ${loop_number} - 1` to `5`
    /// (the group's end node), plus the `4 -> 5` edge. Both routes still reach
    /// `5`, so every round runs `1 -> 2 -> 3`, only the last one also runs
    /// `4` — which asks the controller to break and therefore ends the loop
    /// after that round. The expected values are the same as in the number /
    /// expression cases: two rounds give `[10, 11]` / `22`, three give
    /// `[10, 11, 12]` / `31`.
    #[tokio::test]
    async fn workflow_with_loop_component_always_true_matches_the_advanced_form() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.index}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");

        let sw = BranchComponent::new();
        sw.add_branch(
            BranchCondition::Expression("${l.index} >= ${loop_number} - 1".into()),
            vec!["4"],
            Some("1"),
        )
        .expect("branch 1");
        sw.add_branch(
            BranchCondition::Expression("${l.index} < ${loop_number} - 1".into()),
            vec!["5"],
            Some("2"),
        )
        .expect("branch 2");
        group
            .add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
            .expect("add sw");

        group
            .add_workflow_comp(
                "4",
                &LoopBreakComponent::new(),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 4");
        group
            .add_workflow_comp(
                "5",
                &CommonNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({})),
                    ..Default::default()
                },
            )
            .expect("add 5");

        group.start_nodes(["1"]).expect("start 1");
        group.end_nodes(["5"]).expect("end 5");
        for (source, target) in [("1", "2"), ("2", "3"), ("3", "sw"), ("4", "5")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = LoopComponent::new(
            Arc::new(group),
            json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
        )
        .expect("loop component");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
            .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &loop_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "loop_type": "always_true",
                    "intermediate_var": {"user_var": "${input_number}"},
                })),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_number": 2, "loop_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [10, 11], "user_var": 22})
        );

        let out = flow
            .invoke(
                json!({"input_number": 1, "loop_number": 3}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"array_result": [10, 11, 12], "user_var": 31})
        );
    }

    /// `test_workflow.py:494 test_workflow_with_loop_component_break`
    /// — an `array` loop that stops on the **first** round because the body's
    /// last node is a [`LoopBreakComponent`]: the `3 -> 4` edge runs `4` after
    /// the round's output has been produced, and `4` asks the controller to
    /// break, so the loop never advances to the second element.
    ///
    /// `4` is deliberately **not** part of `start_nodes` / `end_nodes` — the
    /// group still ends at `3` (as in Python); the break node is only reachable
    /// through the `3 -> 4` edge.
    ///
    /// `input_array: [1, 2, 3]` / `input_number: 1` gives `[11]` / `11`
    /// (`1` gets `10 + 1`, `2` gets `10 + 1`, `user_var` picks up `2.result`);
    /// `[4, 5]` / `2` gives `[14]` / `12`.
    #[tokio::test]
    async fn workflow_with_loop_component_break_stops_after_the_first_round() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        group
            .add_workflow_comp(
                "4",
                &LoopBreakComponent::new(),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 4");
        group.start_nodes(["1"]).expect("start 1");
        group.end_nodes(["3"]).expect("end 3");
        for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = LoopComponent::new(
            Arc::new(group),
            json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
        )
        .expect("loop component");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"array": "${input_array}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &loop_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "loop_type": "array",
                    "loop_array": {"item": "${a.array}"},
                    "intermediate_var": {"user_var": "${input_number}"},
                })),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_array": [1, 2, 3], "input_number": 1}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"array_result": [11], "user_var": 11}));

        let out = flow
            .invoke(
                json!({"input_array": [4, 5], "input_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"array_result": [14], "user_var": 12}));
    }

    /// `test_workflow.py:540 test_workflow_with_loop_break` — the
    /// **explicit-construction twin** of the case above: same body (`1 -> 2 ->
    /// 3 -> 4`, the break node hanging off the chain end and reachable only by
    /// the `3 -> 4` edge), same outer graph, same expected outputs.
    ///
    /// The difference is *how the loop is built*: an [`AdvancedLoopComponent`]
    /// with `ArrayCondition({"item": "${a.array}"})`, the `OutputCallback` and
    /// the (rootless) `IntermediateLoopVarCallback` passed as constructor
    /// callbacks, and the break node passed as `break_nodes=[break_node]` —
    /// the very same instance the group registered, so the controller wired in
    /// `AdvancedLoopComponent::new` is visible to the graph's copy. The loop
    /// node's `inputs_schema` is then just `{"input_number":
    /// "${input_number}"}`, since the condition no longer travels through it.
    #[tokio::test]
    async fn workflow_with_loop_break_stops_after_the_first_round() {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.item}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        let break_node = LoopBreakComponent::new();
        group
            .add_workflow_comp("4", &break_node, AddWorkflowCompArgs::default())
            .expect("add 4");
        group.start_nodes(["1"]).expect("start 1");
        group.end_nodes(["3"]).expect("end 3");
        for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
            group
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("body connection");
        }

        let loop_comp = AdvancedLoopComponent::new(
            Arc::new(group),
            Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
            vec![break_node],
            vec![
                Arc::new(OutputCallback::new(json!({
                    "results": "${1.result}",
                    "user_var": "${l.user_var}"
                }))),
                Arc::new(IntermediateLoopVarCallback::new(
                    json!({"user_var": "${input_number}"}),
                )),
            ],
        )
        .expect("advanced loop");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "a",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"array": "${input_array}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &AdvancedLoopHandle(loop_comp),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input_number": "${input_number}"})),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"input_array": [1, 2, 3], "input_number": 1}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"array_result": [11], "user_var": 11}));

        let out = flow
            .invoke(
                json!({"input_array": [4, 5], "input_number": 2}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"array_result": [14], "user_var": 12}));
    }

    /// `test_workflow.py:586 test_simple_stream_workflow` — the first of the
    /// custom-streaming family. `start -> a -> end`, where `a` is a
    /// [`StreamNode`] that writes its two `datas` entries as custom frames
    /// while `invoke` runs.
    ///
    /// Python iterates `flow.stream(...)` with **no** `stream_modes`
    /// argument and filters on `isinstance(chunk, CustomSchema)`, asserting
    /// each frame in order: `{"id": 1, "data": "1"}` then `{"id": 2, "data":
    /// "2"}`. The default mode set is Output + Trace + Custom, so the custom
    /// writer exists; the Rust test asks for the same default (`None`) and
    /// filters frames on the `"custom"` type, which is the tag
    /// [`NodeSessionApi::write_custom_stream`] puts on them.
    #[tokio::test]
    async fn simple_stream_workflow_yields_the_nodes_custom_frames_in_order() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StreamNode {
                datas: vec![json!({"id": 1, "data": "1"}), json!({"id": 2, "data": "2"})],
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        for (source, target) in [("start", "a"), ("a", "end")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(
            json!({"a": 1, "b": "haha"}),
            create_workflow_session(),
            None,
            None,
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream completes");

        let custom: Vec<Value> = chunks
            .lock()
            .expect("lock")
            .iter()
            .filter(|chunk| chunk.type_ == "custom")
            .map(|chunk| chunk.payload.clone())
            .collect();
        assert_eq!(
            custom,
            vec![json!({"id": 1, "data": "1"}), json!({"id": 2, "data": "2"})]
        );
    }

    /// `test_workflow.py:619 test_seq_exec_stream_workflow` — the same shape
    /// with **two** [`StreamNode`]s in sequence: `start -> a -> b -> end`,
    /// where `b` reads its inputs from `a` (`ba: "${a.aa}"`, `bc:
    /// "${a.ac}"`), so the chain is genuinely sequential.
    ///
    /// Both nodes' frames carry their own `node_id`, and Python keeps a
    /// per-node index (`index_dict`) so each node's frames are asserted in
    /// order regardless of how the two nodes' frames interleave. The Rust test
    /// does the same by grouping the custom frames by `payload["node_id"]` and
    /// comparing each group against that node's expected list.
    #[tokio::test]
    async fn seq_exec_stream_workflow_keeps_each_nodes_frames_in_order() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StreamNode {
                datas: vec![
                    json!({"node_id": "a", "id": 1, "data": "1"}),
                    json!({"node_id": "a", "id": 2, "data": "2"}),
                ],
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &StreamNode {
                datas: vec![
                    json!({"node_id": "b", "id": 1, "data": "1"}),
                    json!({"node_id": "b", "id": 2, "data": "2"}),
                ],
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"ba": "${a.aa}", "bc": "${a.ac}"})),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${b.ba}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        for (source, target) in [("start", "a"), ("a", "b"), ("b", "end")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(
            json!({"a": 1, "b": "haha"}),
            create_workflow_session(),
            None,
            None,
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream completes");

        let custom = chunks.lock().expect("lock").clone();
        let custom: Vec<&Value> = custom
            .iter()
            .filter(|chunk| chunk.type_ == "custom")
            .map(|chunk| &chunk.payload)
            .collect();
        for (node_id, expected) in [
            (
                "a",
                vec![
                    json!({"node_id": "a", "id": 1, "data": "1"}),
                    json!({"node_id": "a", "id": 2, "data": "2"}),
                ],
            ),
            (
                "b",
                vec![
                    json!({"node_id": "b", "id": 1, "data": "1"}),
                    json!({"node_id": "b", "id": 2, "data": "2"}),
                ],
            ),
        ] {
            let actual: Vec<Value> = custom
                .iter()
                .filter(|payload| payload["node_id"] == json!(node_id))
                .map(|payload| (*payload).clone())
                .collect();
            assert_eq!(actual, expected, "frames of node {node_id}");
        }
    }

    /// `test_workflow.py:671 test_parallel_exec_stream_workflow` — the fan-out
    /// sibling of the case above: `start` feeds **both** `a` and `b`, and the
    /// two [`StreamNode`]s both feed `end`.
    ///
    /// `b` reads from `start` (`ba: "${start.b}"`, `bc: "${start.d}"`) rather
    /// than from `a`, so the two producers are genuinely independent and their
    /// frames may interleave — which is exactly why Python again asserts
    /// per-node via `index_dict` instead of on the whole sequence. The Rust
    /// test groups by `payload["node_id"]` the same way.
    #[tokio::test]
    async fn parallel_exec_stream_workflow_keeps_each_nodes_frames_in_order() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StreamNode {
                datas: vec![
                    json!({"node_id": "a", "id": 1, "data": "1"}),
                    json!({"node_id": "a", "id": 2, "data": "2"}),
                ],
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &StreamNode {
                datas: vec![
                    json!({"node_id": "b", "id": 1, "data": "1"}),
                    json!({"node_id": "b", "id": 2, "data": "2"}),
                ],
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"ba": "${start.b}", "bc": "${start.d}"})),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${b.ba}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        for (source, target) in [("start", "a"), ("start", "b"), ("a", "end"), ("b", "end")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(
            json!({"a": 1, "b": "haha"}),
            create_workflow_session(),
            None,
            None,
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream completes");

        let custom = chunks.lock().expect("lock").clone();
        let custom: Vec<&Value> = custom
            .iter()
            .filter(|chunk| chunk.type_ == "custom")
            .map(|chunk| &chunk.payload)
            .collect();
        for node_id in ["a", "b"] {
            let actual: Vec<Value> = custom
                .iter()
                .filter(|payload| payload["node_id"] == json!(node_id))
                .map(|payload| (*payload).clone())
                .collect();
            assert_eq!(
                actual,
                vec![
                    json!({"node_id": node_id, "id": 1, "data": "1"}),
                    json!({"node_id": node_id, "id": 2, "data": "2"}),
                ],
                "frames of node {node_id}"
            );
        }
    }

    /// `test_workflow.py:724 test_sub_stream_workflow` — custom frames
    /// produced **inside a sub-workflow** must reach the parent's stream.
    ///
    /// The sub-workflow is `sub_start -> sub_a -> sub_end` with `sub_a` a
    /// [`StreamNode`]; the parent wraps it in a [`SubWorkflowComponent`] and
    /// exposes it as node `a` (`start -> a -> end`). Python streams the parent
    /// with `stream_modes=[BaseStreamMode.CUSTOM]` — **only** Custom — and
    /// asserts each custom chunk in order; the expected frames carry
    /// `node_id: "sub_start"` (the ids inside the sub graph).
    ///
    /// The Rust test asks for the same single mode, so it also pins that a
    /// custom-only parent stream still carries the sub-workflow's frames (the
    /// sub session inherits the parent's writer set).
    #[tokio::test]
    async fn sub_stream_workflow_forwards_the_sub_graph_custom_frames() {
        let mut subflow = Workflow::new(WorkflowCard {
            id: "test_sub_stream_workflow_sub".to_string(),
            ..Default::default()
        });
        subflow
            .set_start_comp(
                "sub_start",
                &IdentityNode,
                Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
                None,
                None,
            )
            .expect("sub start");
        subflow
            .add_workflow_comp(
                "sub_a",
                &StreamNode {
                    datas: vec![
                        json!({"node_id": "sub_start", "id": 1, "data": "1"}),
                        json!({"node_id": "sub_start", "id": 2, "data": "2"}),
                    ],
                },
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"aa": "${sub_start.a}", "ac": "${sub_start.c}"})),
                    ..Default::default()
                },
            )
            .expect("sub a");
        subflow
            .set_end_comp(
                "sub_end",
                &IdentityNode,
                Some(json!({"result": "${sub_a.aa}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("sub end");
        for (source, target) in [("sub_start", "sub_a"), ("sub_a", "sub_end")] {
            subflow
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("sub connection");
        }

        let sub_comp = SubWorkflowComponent::new(subflow, false);
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &sub_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        for (source, target) in [("start", "a"), ("a", "end")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(
            json!({"a": 1, "b": "haha"}),
            create_workflow_session(),
            None,
            Some(vec![StreamMode::Custom]),
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream completes");

        let custom: Vec<Value> = chunks
            .lock()
            .expect("lock")
            .iter()
            .filter(|chunk| chunk.type_ == "custom")
            .map(|chunk| chunk.payload.clone())
            .collect();
        assert_eq!(
            custom,
            vec![
                json!({"node_id": "sub_start", "id": 1, "data": "1"}),
                json!({"node_id": "sub_start", "id": 2, "data": "2"}),
            ]
        );
    }

    /// `test_workflow.py:777 test_nested_workflow` — a nested workflow driven
    /// by `invoke` (no streaming): the inner `flow2`
    /// (`start2 -> a2 -> end2`) is wrapped in a [`SubWorkflowComponent`] and
    /// used as node `composite` of the outer `flow1`.
    ///
    /// `flow1` fans `start` out to a plain node `a1` and to `composite`, and
    /// both feed `end` (`{"b1": "${a1.value}", "b2":
    /// "${composite.result}"}`). `Node1` in `mock_nodes.py:51` is another
    /// `return inputs` component, so all the identity nodes here are
    /// [`IdentityNode`]. Python asserts only the result payload:
    /// `{"b1": 1, "b2": 2}` for inputs `{"a1": 1, "a2": 2}`.
    #[tokio::test]
    async fn nested_workflow_passes_the_inner_result_through_the_composite_node() {
        let mut flow2 = Workflow::new(WorkflowCard::default());
        flow2
            .set_start_comp(
                "start2",
                &IdentityNode,
                Some(json!({"a1": "${input}"})),
                None,
                None,
            )
            .expect("sub start");
        flow2
            .add_workflow_comp(
                "a2",
                &IdentityNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value": "${start2.a1}"})),
                    ..Default::default()
                },
            )
            .expect("sub a2");
        flow2
            .set_end_comp(
                "end2",
                &IdentityNode,
                Some(json!({"result": "${a2.value}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("sub end");
        for (source, target) in [("start2", "a2"), ("a2", "end2")] {
            flow2
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("sub connection");
        }

        let composite = SubWorkflowComponent::new(flow2, false);
        let mut flow1 = Workflow::new(WorkflowCard::default());
        flow1
            .set_start_comp(
                "start",
                &IdentityNode,
                Some(json!({"a1": "${a1}", "a2": "${a2}"})),
                None,
                None,
            )
            .expect("set start");
        flow1
            .add_workflow_comp(
                "a1",
                &IdentityNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value": "${start.a1}"})),
                    ..Default::default()
                },
            )
            .expect("add a1");
        flow1
            .add_workflow_comp(
                "composite",
                &composite,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"input": "${start.a2}"})),
                    ..Default::default()
                },
            )
            .expect("add composite");
        flow1
            .set_end_comp(
                "end",
                &IdentityNode,
                Some(json!({"b1": "${a1.value}", "b2": "${composite.result}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("set end");
        for (source, target) in [
            ("start", "a1"),
            ("start", "composite"),
            ("a1", "end"),
            ("composite", "end"),
        ] {
            flow1
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow1
            .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
            .await
            .expect("workflow completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"b1": 1, "b2": 2}));
    }

    /// `test_workflow.py:807 test_nested_workflow_same_node_id` — the same
    /// nesting as the case above, but the inner and outer graphs **share node
    /// ids** (`start` and `end` in both) and use the real [`Start`] / [`End`]
    /// components rather than the identity mocks.
    ///
    /// Sharing ids is the point: the outer references must resolve against the
    /// outer graph's `start`/`end` while the inner ones stay inside the
    /// sub-workflow. The observable consequence is the **nested output
    /// shape** — the sub-workflow's `End` publishes its dict under `output`,
    /// which is why the outer references spell `${composite.output.result}`
    /// and why the assertion is `{"output": {"b1": 1, "b2": 2, "b3": 2}}`
    /// (Python `result.result`, the workflow output's `result` key).
    ///
    /// The outer `end` is `End({})` — a falsy conf, i.e. no response template
    /// at all (`end_comp.py:39-51`).
    #[tokio::test]
    async fn nested_workflow_with_shared_node_ids_uses_the_real_start_and_end() {
        let mut flow2 = Workflow::new(WorkflowCard::default());
        flow2
            .set_start_comp("start", &Start, Some(json!({"a1": "${input}"})), None, None)
            .expect("sub start");
        flow2
            .add_workflow_comp(
                "a1",
                &IdentityNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value": "${start.a1}"})),
                    ..Default::default()
                },
            )
            .expect("sub a1");
        flow2
            .set_end_comp(
                "end",
                &End::new(Some(json!({}))).expect("End({})"),
                Some(json!({"result": "${a1.value}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("sub end");
        for (source, target) in [("start", "a1"), ("a1", "end")] {
            flow2
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("sub connection");
        }

        let composite = SubWorkflowComponent::new(flow2, false);
        let mut flow1 = Workflow::new(WorkflowCard::default());
        flow1
            .set_start_comp(
                "start",
                &Start,
                Some(json!({"a": "${a1}", "b": "${a2}"})),
                None,
                None,
            )
            .expect("set start");
        flow1
            .add_workflow_comp(
                "composite",
                &composite,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"input": "${start.b}"})),
                    ..Default::default()
                },
            )
            .expect("add composite");
        flow1
            .add_workflow_comp(
                "a1",
                &IdentityNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({
                        "value_different": "${start.a}",
                        "value_different_result": "${composite.output.result}",
                    })),
                    ..Default::default()
                },
            )
            .expect("add a1");
        flow1
            .set_end_comp(
                "end",
                &End::new(Some(json!({}))).expect("End({})"),
                Some(json!({
                    "b1": "${a1.value_different}",
                    "b2": "${composite.output.result}",
                    "b3": "${a1.value_different_result}",
                })),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("set end");
        for (source, target) in [("start", "composite"), ("composite", "a1"), ("a1", "end")] {
            flow1
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow1
            .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
            .await
            .expect("workflow completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"output": {"b1": 1, "b2": 2, "b3": 2}}));
    }

    /// `test_workflow.py:838 test_nested_workflow_same_node_id_with_template` —
    /// the graph of the case above, except the inner `End` now carries a
    /// **response template** (`End(conf={"responseTemplate": "填充结果{{result}}"})`)
    /// instead of the template-less `End({})`.
    ///
    /// The template turns the sub-workflow's output into the rendered string:
    /// the inner `End` publishes its inputs through
    /// [`render_template`](crate::workflow::components::flow::render_template)
    /// (`{{result}}` → `$result` → `safe_substitute`, `end_comp.py:472-482`),
    /// so with `result == 2` the nested output holds `"填充结果2"` under
    /// `response` rather than the raw `result` dict under `output`. That is why
    /// the outer references spell `${composite.response}` here where the case
    /// above spelled `${composite.output.result}`.
    ///
    /// The outer `end` stays `End({})` (no template), still publishing under
    /// `output`.
    #[tokio::test]
    async fn nested_workflow_with_shared_node_ids_renders_the_inner_response_template() {
        let mut flow2 = Workflow::new(WorkflowCard::default());
        flow2
            .set_start_comp("start", &Start, Some(json!({"a1": "${input}"})), None, None)
            .expect("sub start");
        flow2
            .add_workflow_comp(
                "a1",
                &IdentityNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value": "${start.a1}"})),
                    ..Default::default()
                },
            )
            .expect("sub a1");
        flow2
            .set_end_comp(
                "end",
                &End::new(Some(json!({"responseTemplate": "填充结果{{result}}"})))
                    .expect("End(template)"),
                Some(json!({"result": "${a1.value}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("sub end");
        for (source, target) in [("start", "a1"), ("a1", "end")] {
            flow2
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("sub connection");
        }

        let composite = SubWorkflowComponent::new(flow2, false);
        let mut flow1 = Workflow::new(WorkflowCard::default());
        flow1
            .set_start_comp(
                "start",
                &Start,
                Some(json!({"a": "${a1}", "b": "${a2}"})),
                None,
                None,
            )
            .expect("set start");
        flow1
            .add_workflow_comp(
                "composite",
                &composite,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"input": "${start.b}"})),
                    ..Default::default()
                },
            )
            .expect("add composite");
        flow1
            .add_workflow_comp(
                "a1",
                &IdentityNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({
                        "value_different": "${start.a}",
                        "value_different_result": "${composite.response}",
                    })),
                    ..Default::default()
                },
            )
            .expect("add a1");
        flow1
            .set_end_comp(
                "end",
                &End::new(Some(json!({}))).expect("End({})"),
                Some(json!({
                    "b1": "${a1.value_different}",
                    "b2": "${composite.response}",
                    "b3": "${a1.value_different_result}",
                })),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("set end");
        for (source, target) in [("start", "composite"), ("composite", "a1"), ("a1", "end")] {
            flow1
                .add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow1
            .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
            .await
            .expect("workflow completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(
            out.result,
            json!({"output": {"b1": 1, "b2": "填充结果2", "b3": "填充结果2"}})
        );
    }

    /// `test_workflow.py:871 test_stream_comp_workflow` — the first
    /// **component-to-component streaming** case: `start -> a --> b -> end`
    /// where the `a -> b` edge is a *stream* edge rather than a data edge.
    ///
    /// `a` is a `StreamCompNode` (`comp_ability=[STREAM]`): batch in, stream
    /// out — it emits `{"value": i * inputs["value"]}` for `i` in `1..=2`. `b`
    /// is a `CollectCompNode` (`comp_ability=[COLLECT]`): stream in, batch out
    /// — it drains the stream and returns the sum. `invoke({"a": 1})` therefore
    /// carries `1 * (1 + 2) == 3` into the end node as `{"result1": 3}`
    /// (Python asserts `idx * sum(range(1, 3))`).
    ///
    /// Two schema layers are in play at once: `inputs_schema` describes the
    /// *batch* projection (`b`'s `value1` reads `${a.value}`), while
    /// `stream_inputs_schema` describes how each *chunk* is projected before
    /// the consumer sees it (`b`'s `value` leaf is fed `${a.value}` of every
    /// frame). The collect fixture's `value` leaf therefore arrives as a parked
    /// chunk stream yielding the numbers `1` and `2`.
    #[tokio::test]
    async fn stream_comp_workflow_collects_the_producers_chunks() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StreamCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CollectCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value1": "${a.value}"})),
                stream_inputs_schema: Some(json!({"value": "${a.value}"})),
                comp_ability: Some(vec![ComponentAbility::Collect]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result1": "${b.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start->a");
        flow.add_stream_connection("a", "b").expect("a->b (stream)");
        flow.add_connection(EdgeSource::Single("b".to_string()), "end")
            .expect("b->end");

        let idx = 1;
        let out = flow
            .invoke(json!({"a": idx}), create_workflow_session(), None)
            .await
            .expect("workflow completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result1": idx * 3}));
    }

    /// `test_workflow.py:889 test_transform_workflow` — `start -> a --> b --> c
    /// -> end`, i.e. the previous case with a `TRANSFORM` node spliced into the
    /// stream chain: `a` (stream out) `--> b` (stream in/out) `--> c` (stream
    /// in, sum out) `-> end`.
    ///
    /// `b` is a `TransformCompNode` (`comp_ability=[TRANSFORM]`,
    /// `mock_nodes.py:222-243`): each chunk of its `value` leaf is re-wrapped
    /// as `{"value": chunk}` and forwarded. The chunk count and their values
    /// are unchanged, so `c` still sums `1 + 2` and the end node sees
    /// `{"result": 3}` — the same assertion as the `STREAM -> COLLECT` case,
    /// which is the point: a `TRANSFORM` hop is transparent to the values.
    #[tokio::test]
    async fn transform_workflow_passes_the_chunks_through_unchanged() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StreamCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &TransformCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value1": "${a.value}"})),
                stream_inputs_schema: Some(json!({"value": "${a.value}"})),
                comp_ability: Some(vec![ComponentAbility::Transform]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "c",
            &CollectCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value1": "${b.value}"})),
                stream_inputs_schema: Some(json!({"value": "${b.value}"})),
                comp_ability: Some(vec![ComponentAbility::Collect]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add c");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${c.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start->a");
        flow.add_stream_connection("a", "b").expect("a->b (stream)");
        flow.add_stream_connection("b", "c").expect("b->c (stream)");
        flow.add_connection(EdgeSource::Single("c".to_string()), "end")
            .expect("c->end");

        let out = flow
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .expect("workflow completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": 3}));
    }

    /// `test_workflow.py:914 test_five_transform_workflow` — `start -> a --> b
    /// --> c --> d --> e --> f --> g -> end`: the previous case with **five**
    /// `TRANSFORM` nodes chained instead of one.
    ///
    /// Every hop re-wraps each chunk as `{"value": chunk}`, so the payload is
    /// unchanged down the whole chain and `g` (the `CollectCompNode`) still sums
    /// `1 + 2 == 3`. The point of the case is that a long chain of stream hops
    /// neither drops nor reorders a chunk — six stream edges in series.
    #[tokio::test]
    async fn five_transform_workflow_keeps_the_chunks_along_the_whole_chain() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a": "${a}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StreamCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add a");
        // b -> c -> d -> e -> f, each a TRANSFORM reading the previous hop.
        for (id, source) in [("b", "a"), ("c", "b"), ("d", "c"), ("e", "d"), ("f", "e")] {
            flow.add_workflow_comp(
                id,
                &TransformCompNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value1": format!("${{{source}.value}}")})),
                    stream_inputs_schema: Some(json!({"value": format!("${{{source}.value}}")})),
                    comp_ability: Some(vec![ComponentAbility::Transform]),
                    wait_for_all: Some(true),
                    ..Default::default()
                },
            )
            .expect("add transform hop");
        }
        flow.add_workflow_comp(
            "g",
            &CollectCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value1": "${f.value}"})),
                stream_inputs_schema: Some(json!({"value": "${f.value}"})),
                comp_ability: Some(vec![ComponentAbility::Collect]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add g");
        flow.set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"result": "${g.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".to_string()), "a")
            .expect("start->a");
        for (source, target) in [
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("d", "e"),
            ("e", "f"),
            ("f", "g"),
        ] {
            flow.add_stream_connection(source, target)
                .expect("stream hop");
        }
        flow.add_connection(EdgeSource::Single("g".to_string()), "end")
            .expect("g->end");

        let out = flow
            .invoke(json!({"a": 1}), create_workflow_session(), None)
            .await
            .expect("workflow completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": 3}));
    }

    /// `test_workflow.py:959 test_end_stream_with_parallel_stream_and_transform_inputs`
    /// — a **streaming End node** fed by two producers at once: `A` (STREAM)
    /// straight into the end node, and `B` (STREAM) into a `TRANSFORM` `C`
    /// which forwards into the same end node.
    ///
    /// The end node carries an `stream_inputs_schema` whose two entries are
    /// **nested objects** (`result_a: {a, op, b, result}` from `A`, `result_c:
    /// {…}` from `C`), and `response_mode="streaming"` turns those into the
    /// `END_NODE_STREAM` wire frames (`end_comp.rs:1022-1035`) — one frame per
    /// streamed leaf, `{"output": {"<entry>.<leaf>": value}}`.
    ///
    /// `ComputeComponent2` announces `a + b` field by field (`a`, `op`, `b`,
    /// `result`), so `1 + 2` streams out as four frames per producer and the
    /// case asserts all eight, in order: `A`'s four first, then `C`'s four.
    #[tokio::test]
    async fn end_stream_with_parallel_stream_and_transform_inputs_yields_all_eight_frames() {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start_id",
            &Start,
            Some(json!({"a": "${user_inputs.a}", "b": "${user_inputs.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.set_end_comp(
            "end_id",
            &End::default(),
            None,
            None,
            Some(json!({
                "result_a": {"a": "${A.a}", "op": "${A.op}", "b": "${A.b}", "result": "${A.result}"},
                "result_c": {"a": "${C.a}", "op": "${C.op}", "b": "${C.b}", "result": "${C.result}"},
            })),
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");

        let component_inputs = json!({"a": "${start_id.a}", "b": "${start_id.b}"});
        for id in ["A", "B"] {
            flow.add_workflow_comp(
                id,
                &ComputeComponent2,
                AddWorkflowCompArgs {
                    inputs_schema: Some(component_inputs.clone()),
                    comp_ability: Some(vec![ComponentAbility::Stream]),
                    wait_for_all: Some(true),
                    ..Default::default()
                },
            )
            .expect("add stream producer");
        }
        flow.add_workflow_comp(
            "C",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                stream_inputs_schema: Some(json!({
                    "data": {"a": "${B.a}", "op": "${B.op}", "b": "${B.b}", "result": "${B.result}"},
                })),
                comp_ability: Some(vec![ComponentAbility::Transform]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add C");

        flow.add_connection(EdgeSource::Single("start_id".to_string()), "A")
            .expect("start->A");
        flow.add_connection(EdgeSource::Single("start_id".to_string()), "B")
            .expect("start->B");
        flow.add_stream_connection("A", "end_id")
            .expect("A->end (stream)");
        flow.add_stream_connection("B", "C").expect("B->C (stream)");
        flow.add_stream_connection("C", "end_id")
            .expect("C->end (stream)");

        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(
            json!({"user_inputs": {"a": 1, "b": 2}}),
            create_workflow_session(),
            None,
            Some(vec![StreamMode::Output]),
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream completes");

        let end_frames: Vec<Value> = chunks
            .lock()
            .expect("lock")
            .iter()
            .filter(|chunk| chunk.type_ == "end node stream")
            .map(|chunk| chunk.payload.clone())
            .collect();
        let expected: Vec<Value> = [
            ("result_a", "a", json!(1)),
            ("result_a", "op", json!("+")),
            ("result_a", "b", json!(2)),
            ("result_a", "result", json!(3)),
            ("result_c", "a", json!(1)),
            ("result_c", "op", json!("+")),
            ("result_c", "b", json!(2)),
            ("result_c", "result", json!(3)),
        ]
        .into_iter()
        .map(|(entry, leaf, value)| json!({"output": {format!("{entry}.{leaf}"): value}}))
        .collect();
        assert_eq!(end_frames, expected);
    }
}
