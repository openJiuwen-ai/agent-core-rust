//! Component contract — Rust port of
//! `openjiuwen/core/workflow/components/component.py` (v0.1.19, 293 lines).
//!
//! | Python (component.py) | Rust | Note |
//! |---|---|---|
//! | `_apply_callback_framework_to_executable` (22-73) + `__init_subclass__` (91-93) | [`ComponentHooks`] + [`with_callbacks`] | class-definition-time AOP → explicit decorator (design §9.5). The framework lives behind a trait: `workflow` is an orchestration-layer module and must not depend upward on `runner` (structure rules §1) — the runner layer adapts the trait to its `CallbackFramework` |
//! | `@with_session_for_class` (76) | — **deferred** | binds the current-session contextvar around ability calls (session/`__init__.py:86`). Rust's `SessionContextHolder` (session/context_holder.rs) is thread-local with a documented async caveat and has **no consumers** today — deferred until a consumer lands; the seam stays in the `on_*` hooks where the wrapper is built |
//! | `ComponentExecutable(Executable)` (77) | [`ComponentExecutable`] + blanket `impl Executable` | see the vtable section below |
//! | the 4 `on_*` hooks (95-122) | provided `on_*` defaults | the `isinstance(session, NodeSession)` gate becomes [`BaseSession::as_node_session`]; `Session(session, mode)` → `NodeSessionApi::new(node, mode)` (`invoke`/`stream` → mode `false`, `collect`/`transform` → `true`, verbatim); the four reason strings are verbatim — including `on_transform`'s differing wording ("session **is not** NodeSession") |
//! | the 4 ability defaults (124-217) | provided `invoke`/`stream`/`collect`/`transform` | see divergences (bug fix) |
//! | `_apply_callback_framework_to_executable(ComponentExecutable)` (220) | — | wraps the base class's own methods; the Rust decorator wraps instances, so there is no class-level pass to mirror |
//! | `ComponentComposable` (223-269) | [`ComponentComposable`] | `add_component` default body kept; `to_executable` required (see divergences) |
//! | `WorkflowComponent` (272-293) | [`WorkflowComponent`] | Python's `...` body → the supertrait pair |
//!
//! # The vtable encoding (why `ComponentExecutable` does not extend `Executable`)
//!
//! Python's `class ComponentExecutable(Executable)` overrides the four `on_*`
//! so every subclass inherits the session-wrapping hooks. Rust cannot inherit
//! method *implementations* through a subtrait redeclaration usefully: the
//! engine holds `Arc<dyn Executable>`, and a `dyn Executable` vtable resolves
//! `on_invoke` to `Executable`'s own (not-implemented) default even when the
//! concrete type also implements a subtrait that redeclares it. So:
//!
//! - [`ComponentExecutable`] is a standalone trait: the four `on_*` wrapping
//!   hooks (with the Python bodies) + the four ability methods + the
//!   `Executable` probe surface redeclared (Python inherits it; components
//!   like `End.set_mix` / `SubWorkflowComponent.graph_invoker` override it —
//!   end_comp.py:53, workflow_comp.py:87).
//! - A blanket [`impl<T: ComponentExecutable + ?Sized> Executable for T`]
//!   forwards every `Executable` method to the `ComponentExecutable` one, so
//!   `Arc<dyn Executable>` dispatches to the wrapping hooks. Consequence (by
//!   design): a component-side type implements `ComponentExecutable`, never a
//!   manual `impl Executable` (that is an E0119 overlap with the blanket);
//!   executables outside the component contract (e.g. the loop machinery's
//!   direct `Executable` impls) keep implementing `Executable` directly.
//!
//! # Divergences from Python (documented)
//!
//! - **`invoke`'s default error text is fixed**: Python's message says
//!   `missing required method: stream()` inside the `invoke` default — a
//!   copy-paste bug (component.py:140-141). The design doc (§9.5) mandates
//!   writing the correct name; the signature line is likewise the real Rust
//!   signature per method (Python's always says `-> AsyncIterator[Output]`,
//!   wrong for the batch-out pair).
//! - **`to_executable` is required**: Python's default is the
//!   `isinstance(self, Executable)` runtime probe returning `self`. The
//!   static analogue is each component's own one-line impl —
//!   `Arc::new(self.clone())` for self-executable components (Start/End/
//!   Branch/SubWorkflow/Loop), a separate executable for config holders
//!   (`LLMComponent` → `LLMExecutable`, llm_comp.py:805). Cloning replaces
//!   Python's same-object return (Rust cannot conjure an owned `Arc<Self>`
//!   from `&self`); components are config holders, so a clone is equivalent.
//! - **`ctx` is `Option<&Value>`**, not `&ModelContext`: follows the C14/C15
//!   `Executable` surface (the vertex stores context as a `Value`; payloads
//!   are `serde_json::Value` throughout the port).
//! - **Lazy generator bodies become eager `Result`s**: Python's `on_stream`/
//!   `on_transform` are async generators whose body (including the
//!   isinstance gate) runs on first `__anext__`; the Rust hooks return the
//!   stream eagerly, so the gate fires at hook entry — the same point in the
//!   orchestration (the vertex awaits then polls immediately). Same decision
//!   as the C14 `Executable` port.
//! - **The hooks seam splits input-side stages by ability shape**:
//!   Python's `transform_io` input stage receives the raw inputs whatever
//!   they are; Rust has `Value` (batch-in) vs [`InputValue`] (stream-in), so
//!   the trait carries [`ComponentHooks::transform_batch_input`] and
//!   [`ComponentHooks::transform_stream_input`]. Batch stages borrow
//!   ([`ComponentIo`] — `Value` is `Sync`); stream stages take
//!   [`ComponentStreamIo`] **by value and thread it back** — `InputValue` is
//!   `!Sync` (the boxed stream variant), so a borrowed view cannot cross an
//!   `await` in a `Send` hook future. The stage ORDER is Python's wrapper
//!   composition (emit_after ∘ transform_io ∘ emit_before, outermost
//!   first): `transform_input` → `before` → *ability* → `transform_output`
//!   → `after` — output-side stages fire per stream item for the stream-out
//!   abilities (frame / per_item modes).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::graph::base::Graph;
use crate::graph::executable::{Executable, GraphStream, InputValue};
use crate::graph::GraphError;
use crate::session::internal::{BaseSession, NodeSession};
use crate::session::node_session_api::NodeSessionApi;

// ---- the four component-io events (runner/callback/events.py:142-145) ----

/// The component-io event names (Python `WorkflowEvents.COMPONENT_*`,
/// `runner/callback/events.py:142-145`; scope `_framework`). Declared in the
/// workflow layer — not `runner` — because `workflow` must not depend upward
/// on `runner` (structure rules §1); the strings are the wire contract with
/// the runner-side `CallbackFramework`. The `WORKFLOW_*` half of the Python
/// class belongs to the `Workflow` facade and lands with C27/C28.
pub mod workflow_events {
    /// Batch-in (`on_invoke`/`on_stream` input stage).
    pub const COMPONENT_BATCH_INPUT: &str = "_framework:workflow_component_batch_input";
    /// Batch-out (`on_invoke`/`on_collect` output stage).
    pub const COMPONENT_BATCH_OUTPUT: &str = "_framework:workflow_component_batch_output";
    /// Stream-in (`on_collect`/`on_transform` input stage).
    pub const COMPONENT_STREAM_INPUT: &str = "_framework:workflow_component_stream_input";
    /// Stream-out (`on_stream`/`on_transform` per-item output stage).
    pub const COMPONENT_STREAM_OUTPUT: &str = "_framework:workflow_component_stream_output";
}

use workflow_events::{
    COMPONENT_BATCH_INPUT, COMPONENT_BATCH_OUTPUT, COMPONENT_STREAM_INPUT, COMPONENT_STREAM_OUTPUT,
};

// ---- ComponentExecutable (component.py:77-217) ----

/// Interface for executable workflow components (Python `ComponentExecutable`,
/// component.py:77): the four I/O patterns every component picks from.
///
/// Implement the **ability methods** (`invoke`/`stream`/`collect`/
/// `transform`); the `on_*` hooks (the engine's entry points, via the blanket
/// [`Executable`] impl) type-gate the session, wrap it into a
/// [`NodeSessionApi`] (Python's `node.Session`) with the ability's stream
/// mode, and dispatch. The probe surface (`skip_trace`/`class_name`/…) is the
/// `Executable` surface redeclared so components can override it here and the
/// blanket forwards it.
#[async_trait]
pub trait ComponentExecutable: Send + Sync {
    // ---- on_* wrapping hooks (component.py:95-122) ----

    /// Python `on_invoke` (component.py:95-99) — batch in, batch out, the
    /// wrapped session is NOT stream-mode.
    async fn on_invoke(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        let node = require_node_session(
            session.as_ref(),
            "session type must be NodeSession when on_invoke",
        )?;
        self.invoke(inputs, NodeSessionApi::new(node, false), ctx)
            .await
            .map_err(GraphError::from)
    }

    /// Python `on_stream` (component.py:101-107) — batch in, stream out, the
    /// wrapped session is NOT stream-mode.
    async fn on_stream(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        let node = require_node_session(
            session.as_ref(),
            "session type must be NodeSession when on_stream",
        )?;
        self.stream(inputs, NodeSessionApi::new(node, false), ctx)
            .await
            .map_err(GraphError::from)
    }

    /// Python `on_collect` (component.py:109-114) — stream in, batch out,
    /// the wrapped session IS stream-mode (the interact guard).
    async fn on_collect(
        &self,
        inputs: InputValue,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        let node = require_node_session(
            session.as_ref(),
            "session type must be NodeSession when on_collect",
        )?;
        self.collect(inputs, NodeSessionApi::new(node, true), ctx)
            .await
            .map_err(GraphError::from)
    }

    /// Python `on_transform` (component.py:116-122) — stream in, stream out,
    /// stream-mode session. (Upstream's gate reason differs in wording from
    /// the other three — "session **is not** NodeSession" — preserved.)
    async fn on_transform(
        &self,
        inputs: InputValue,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        let node = require_node_session(
            session.as_ref(),
            "session is not NodeSession when on_transform",
        )?;
        self.transform(inputs, NodeSessionApi::new(node, true), ctx)
            .await
            .map_err(GraphError::from)
    }

    // ---- the four ability methods (component.py:124-217) ----

    /// Batch in, batch out (Python `invoke`, component.py:124).
    async fn invoke(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Err(component_not_implemented::<Self>(
            "invoke",
            "async fn invoke(&self, inputs: Value, session: NodeSessionApi, ctx: Option<&Value>) -> Result<Value, BaseError>",
        ))
    }

    /// Batch in, stream out (Python `stream`, component.py:148).
    async fn stream(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        Err(component_not_implemented::<Self>(
            "stream",
            "async fn stream(&self, inputs: Value, session: NodeSessionApi, ctx: Option<&Value>) -> Result<GraphStream<Value>, BaseError>",
        ))
    }

    /// Stream in, batch out (Python `collect`, component.py:172).
    async fn collect(
        &self,
        _inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Err(component_not_implemented::<Self>(
            "collect",
            "async fn collect(&self, inputs: InputValue, session: NodeSessionApi, ctx: Option<&Value>) -> Result<Value, BaseError>",
        ))
    }

    /// Stream in, stream out (Python `transform`, component.py:196).
    async fn transform(
        &self,
        _inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        Err(component_not_implemented::<Self>(
            "transform",
            "async fn transform(&self, inputs: InputValue, session: NodeSessionApi, ctx: Option<&Value>) -> Result<GraphStream<Value>, BaseError>",
        ))
    }

    // ---- the Executable probe surface, redeclared (inherited upstream) ----
    // The blanket `impl Executable` below forwards each of these; components
    // override them HERE (Python: end_comp.py:53 set_mix, workflow_comp.py:87
    // graph_invoker, loop_comp.py:132/312 skip_trace, llm_comp.py:602
    // get_stream_output, intent_detection_comp.py:236 post_commit).

    /// Python `skip_trace` (executable.py:50).
    fn skip_trace(&self) -> bool {
        false
    }

    /// Python `graph_invoker` (executable.py:53).
    fn graph_invoker(&self) -> bool {
        false
    }

    /// Python `post_commit` (executable.py:56).
    fn post_commit(&self) -> bool {
        true
    }

    /// Python `component_type` (executable.py:59).
    fn component_type(&self) -> &str {
        ""
    }

    /// Python `type(executable).__name__` (vertex.py:88) — the node type the
    /// `NodeSession` records for trace metadata. Overriding impls return
    /// their class name (default `""`, same as `Executable`).
    fn class_name(&self) -> &str {
        ""
    }

    /// Python `hasattr(executable, "set_mix")` probe (vertex.py:109).
    fn set_mix(&self) {}

    /// Python `hasattr(executable, "get_stream_output")` probe (vertex.py:625).
    fn stream_output(&self) -> Option<Value> {
        None
    }

    /// Python `getattr(executable, '_template', None)` probe (vertex.py:447).
    fn template_data_source_count(&self) -> Option<usize> {
        None
    }

    /// Companion setter for [`ComponentExecutable::template_data_source_count`].
    fn set_data_source_count(&self, _n: usize) {}
}

/// Python `isinstance(session, NodeSession)` + `build_error(
/// WORKFLOW_INNER_ORCHESTRATION_ERROR, reason=...)` (component.py:96-98 and
/// siblings) — the probe is the promoted [`BaseSession::as_node_session`].
pub(crate) fn require_node_session(
    session: &dyn BaseSession,
    reason: &str,
) -> Result<NodeSession, BaseError> {
    session.as_node_session().cloned().ok_or_else(|| {
        build_error_with_kv(
            StatusCode::WorkflowInnerOrchestrationError,
            "",
            &[("reason", json!(reason))],
        )
    })
}

/// The shared shape of the four Python ability-default messages
/// (component.py:142-146 and siblings): class via `std::any::type_name`
/// (crate convention), method name CORRECT for every ability (upstream
/// `invoke`'s copy-paste `stream()` — fixed, see module docs), signature line
/// Rust-ified.
fn component_not_implemented<T: ?Sized>(method: &str, rust_sig: &str) -> BaseError {
    build_error(
        StatusCode::Error,
        format!(
            "Component '{}' is missing required method: {method}()\n  → Expected signature: {rust_sig}",
            std::any::type_name::<T>(),
        ),
    )
}

/// Python's `class ComponentExecutable(Executable)` inheritance, re-encoded
/// so the engine's `Arc<dyn Executable>` vtable dispatches to the wrapping
/// `on_*` hooks (see the vtable section in the module docs). Components
/// customize hooks + probes through `ComponentExecutable`; a manual
/// `impl Executable for T` where `T: ComponentExecutable` is an E0119 overlap
/// with this blanket — by design.
///
/// Each hook forwards to the `ComponentExecutable` one, which sends its
/// `Result<_, BaseError>` through `GraphError::from` — **not** a plain
/// `GraphError::Execution` wrap: that conversion lifts a `GraphInterrupt`
/// flattened into the error's source (the ability signatures cannot name it)
/// back onto [`GraphError::Interrupt`], so `session.interact` suspends the
/// graph exactly as Python's `except GraphInterrupt: raise` does.
#[async_trait]
impl<T: ComponentExecutable + ?Sized> Executable for T {
    async fn on_invoke(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        ComponentExecutable::on_invoke(self, inputs, session, ctx).await
    }

    async fn on_stream(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        ComponentExecutable::on_stream(self, inputs, session, ctx).await
    }

    async fn on_collect(
        &self,
        inputs: InputValue,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        ComponentExecutable::on_collect(self, inputs, session, ctx).await
    }

    async fn on_transform(
        &self,
        inputs: InputValue,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        ComponentExecutable::on_transform(self, inputs, session, ctx).await
    }

    fn skip_trace(&self) -> bool {
        ComponentExecutable::skip_trace(self)
    }

    fn graph_invoker(&self) -> bool {
        ComponentExecutable::graph_invoker(self)
    }

    fn post_commit(&self) -> bool {
        ComponentExecutable::post_commit(self)
    }

    fn component_type(&self) -> &str {
        ComponentExecutable::component_type(self)
    }

    fn class_name(&self) -> &str {
        ComponentExecutable::class_name(self)
    }

    fn set_mix(&self) {
        ComponentExecutable::set_mix(self)
    }

    fn stream_output(&self) -> Option<Value> {
        ComponentExecutable::stream_output(self)
    }

    fn template_data_source_count(&self) -> Option<usize> {
        ComponentExecutable::template_data_source_count(self)
    }

    fn set_data_source_count(&self, n: usize) {
        ComponentExecutable::set_data_source_count(self, n)
    }
}

// ---- ComponentComposable (component.py:223-269) ----

/// Graph construction, separated from execution (Python `ComponentComposable`,
/// component.py:223).
pub trait ComponentComposable: Send + Sync {
    /// Add this component to a workflow graph (Python `add_component`,
    /// component.py:235-248): default body registers `self.to_executable()`
    /// under `node_id`. Overriding components (branch / sub-workflow /
    /// intent-detection) attach routers or branch targets first.
    fn add_component(
        &self,
        graph: &mut dyn Graph,
        node_id: &str,
        wait_for_all: bool,
    ) -> Result<(), BaseError> {
        graph
            .add_node(node_id, self.to_executable(), wait_for_all)
            .map(|_| ())
    }

    /// Convert to the runtime executable (Python `to_executable`,
    /// component.py:250-269). **Required** in Rust: Python's default is the
    /// `isinstance(self, Executable)` runtime probe returning `self` — the
    /// static analogue is each component's one-line impl (see module docs:
    /// `Arc::new(self.clone())` for self-executable components, a separate
    /// executable for config holders).
    fn to_executable(&self) -> Arc<dyn Executable>;

    /// Promoted `isinstance(workflow_comp, LoopBreakComponent)`
    /// (`loop_comp.py:81`) — the probe `LoopGroup::add_workflow_comp`
    /// collects its break nodes through (design §5.4: `isinstance` becomes a
    /// typed accessor so the loop package can be reached from this module
    /// without a downcast). Same convention as
    /// [`Selector::branch_targets`](crate::graph::pregel::router::Selector::branch_targets)
    /// and [`BaseSession::as_node_session`](crate::session::internal::BaseSession::as_node_session).
    fn as_loop_break_component(
        &self,
    ) -> Option<&crate::workflow::components::flow::r#loop::loop_comp::LoopBreakComponent> {
        None
    }

    /// Promoted `isinstance(workflow_comp, LoopComponent)` (`loop_comp.py:79`)
    /// — the probe `LoopGroup::add_workflow_comp` rejects nested loop
    /// components through (`"cannot add 'LoopComponent' to a loop group."`).
    /// Same convention as [`ComponentComposable::as_loop_break_component`].
    /// C32.2.
    fn as_loop_component(
        &self,
    ) -> Option<&crate::workflow::components::flow::r#loop::loop_comp::LoopComponent> {
        None
    }

    /// Promoted `isinstance(component, SubWorkflowComponent)` (`drawable.py:74`)
    /// — the visualizer draws the nested workflow's shadow graph through it.
    /// C37.
    fn as_sub_workflow_component(
        &self,
    ) -> Option<&crate::workflow::components::flow::workflow_comp::SubWorkflowComponent> {
        None
    }

    /// Promoted `isinstance(component, BranchComponent)` (`drawable.py:77`) —
    /// the visualizer reaches the component's router (and through it the
    /// branch labels) via this probe. C37.
    fn as_branch_component(
        &self,
    ) -> Option<&crate::workflow::components::flow::branch_comp::BranchComponent> {
        None
    }

    /// Promoted `isinstance(component, IntentDetectionComponent)`
    /// (`drawable.py:77`) — the intent component's inner router is a
    /// [`BranchRouter`](crate::workflow::components::flow::BranchRouter) too
    /// (C34.3), so the visualizer treats the pair alike. C37.
    fn as_intent_detection_component(
        &self,
    ) -> Option<&crate::workflow::components::llm::intent_detection_comp::IntentDetectionComponent>
    {
        None
    }
}

// ---- WorkflowComponent (component.py:272-293) ----

/// The standard "both halves" component: executable + composable (Python
/// `WorkflowComponent(ComponentExecutable, ComponentComposable)`,
/// component.py:272). Python's body is `...`; Rust's is the supertrait pair.
pub trait WorkflowComponent: ComponentExecutable + ComponentComposable {}

// ---- ComponentHooks + with_callbacks (component.py:22-73, 91-93) ----

/// What the input-side hook stages see: the ability call's inputs + session +
/// context (Python `_do_trigger` passes them to every subscriber,
/// decorator.py:221-236).
pub struct ComponentIo<'a> {
    /// Batch-in payload (`invoke`/`stream` abilities).
    pub inputs: &'a Value,
    pub session: &'a Arc<dyn BaseSession>,
    pub context: Option<&'a Value>,
}

/// The stream-in counterpart of [`ComponentIo`] (`collect`/`transform`
/// abilities): the raw stream-or-map input. **Owned** — [`InputValue`] is
/// `!Sync` (the boxed stream variant), so a borrowed view cannot cross an
/// `await` in a `Send` hook future; the stream stages take this by value and
/// return it, threading the input through (identity defaults pass it along
/// untouched).
pub struct ComponentStreamIo {
    pub inputs: InputValue,
    pub session: Arc<dyn BaseSession>,
    pub context: Option<Value>,
}

/// The callback seam Python installs at class-definition time
/// (`__init_subclass__` → `_apply_callback_framework_to_executable`,
/// component.py:22-73/91-93). Method rewriting is not portable, so the hooks
/// are an injected trait (design §9.5) the runner layer will adapt to its
/// `CallbackFramework` (workflow must not name `runner` types). The default
/// bodies are the identity — matching Python's no-subscribers paths (the
/// `_TRANSFORM_NOOP` sentinel, decorator.py:24) and its framework-unavailable
/// fallback (the try/except at component.py:68-73).
///
/// Stage order (Python's composition `emit_after ∘ transform_io ∘
/// emit_before`, outermost first): `transform_*_input` → `before*` → *the
/// ability* → `transform_output` → `after`; the output stages fire per stream
/// item for the stream-out abilities (frame / per_item modes).
#[async_trait]
pub trait ComponentHooks: Send + Sync {
    /// transform_io's input stage, batch-in abilities (`invoke`/`stream`;
    /// event `COMPONENT_BATCH_INPUT`). `Some` replaces the inputs.
    async fn transform_batch_input(&self, _event: &str, _io: &ComponentIo<'_>) -> Option<Value> {
        None
    }

    /// emit_before, batch-in abilities. Sees the ALREADY transformed inputs
    /// (Python's emit_before wrapper is innermost, decorator.py:647-661).
    async fn before_batch(&self, _event: &str, _io: &ComponentIo<'_>) {}

    /// transform_io's input stage, stream-in abilities (`collect`/
    /// `transform`; event `COMPONENT_STREAM_INPUT`). Takes the input by
    /// value and returns it — replace `io.inputs` to swap a stream for a
    /// plain value (Python subscribers may, decorator.py:921-961); return
    /// `io` unchanged for the identity.
    async fn transform_stream_input(
        &self,
        _event: &str,
        io: ComponentStreamIo,
    ) -> ComponentStreamIo {
        io
    }

    /// emit_before, stream-in abilities. Observer — sees the transformed
    /// input; threads it back unchanged (ownership, see the struct docs).
    async fn before_stream(&self, _event: &str, io: ComponentStreamIo) -> ComponentStreamIo {
        io
    }

    /// transform_io's output stage (frame mode) — batch results AND stream
    /// items alike. `Some` replaces the output.
    async fn transform_output(&self, _event: &str, _output: &Value) -> Option<Value> {
        None
    }

    /// emit_after — batch results and per-item stream values (per_item mode).
    /// Observes the ALREADY transformed output.
    async fn after(&self, _event: &str, _output: &Value) {}
}

/// The identity hooks — Python with the decorator never applied (framework
/// unavailable, component.py:68-73) or with no subscribers (every stage a
/// no-op). Also the default-body contract in one type.
pub struct NoComponentHooks;

#[async_trait]
impl ComponentHooks for NoComponentHooks {}

/// The explicit decorator (design §9.5): wrap an executable with callback
/// hooks around its four `on_*` entry points. Python applies the same
/// wrapping at subclass-definition time; Rust cannot rewrite methods after
/// `impl`, so composition happens at the `Arc<dyn Executable>` seam.
pub fn with_callbacks(
    exec: Arc<dyn Executable>,
    hooks: Arc<dyn ComponentHooks>,
) -> Arc<dyn Executable> {
    Arc::new(WithCallbacks { inner: exec, hooks })
}

struct WithCallbacks {
    inner: Arc<dyn Executable>,
    hooks: Arc<dyn ComponentHooks>,
}

/// transform_io frame-mode + emit_after per_item applied to every stream
/// item: `transform_output` (may replace) then `after` (observer), then the
/// item flows on (Python async_gen_wrapper + async_gen_per_item_wrapper,
/// decorator.py:647-663 + 352-363).
fn frame_stream(
    stream: GraphStream<Value>,
    hooks: Arc<dyn ComponentHooks>,
    event: &'static str,
) -> GraphStream<Value> {
    use futures::TryStreamExt;
    Box::pin(stream.and_then(move |item| {
        let hooks = hooks.clone();
        async move {
            let transformed = hooks.transform_output(event, &item).await;
            let item = transformed.unwrap_or(item);
            hooks.after(event, &item).await;
            Ok(item)
        }
    }))
}

#[async_trait]
impl Executable for WithCallbacks {
    async fn on_invoke(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        let transformed = self
            .hooks
            .transform_batch_input(
                COMPONENT_BATCH_INPUT,
                &ComponentIo {
                    inputs: &inputs,
                    session: &session,
                    context: ctx,
                },
            )
            .await;
        let inputs = transformed.unwrap_or(inputs);
        self.hooks
            .before_batch(
                COMPONENT_BATCH_INPUT,
                &ComponentIo {
                    inputs: &inputs,
                    session: &session,
                    context: ctx,
                },
            )
            .await;
        let result = self.inner.on_invoke(inputs, session, ctx).await?;
        let transformed = self
            .hooks
            .transform_output(COMPONENT_BATCH_OUTPUT, &result)
            .await;
        let result = transformed.unwrap_or(result);
        self.hooks.after(COMPONENT_BATCH_OUTPUT, &result).await;
        Ok(result)
    }

    async fn on_stream(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        let transformed = self
            .hooks
            .transform_batch_input(
                COMPONENT_BATCH_INPUT,
                &ComponentIo {
                    inputs: &inputs,
                    session: &session,
                    context: ctx,
                },
            )
            .await;
        let inputs = transformed.unwrap_or(inputs);
        self.hooks
            .before_batch(
                COMPONENT_BATCH_INPUT,
                &ComponentIo {
                    inputs: &inputs,
                    session: &session,
                    context: ctx,
                },
            )
            .await;
        let stream = self.inner.on_stream(inputs, session, ctx).await?;
        Ok(frame_stream(
            stream,
            self.hooks.clone(),
            COMPONENT_STREAM_OUTPUT,
        ))
    }

    async fn on_collect(
        &self,
        inputs: InputValue,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        let io = self
            .hooks
            .transform_stream_input(
                COMPONENT_STREAM_INPUT,
                ComponentStreamIo {
                    inputs,
                    session,
                    context: ctx.cloned(),
                },
            )
            .await;
        let io = self.hooks.before_stream(COMPONENT_STREAM_INPUT, io).await;
        let result = self.inner.on_collect(io.inputs, io.session, ctx).await?;
        let transformed = self
            .hooks
            .transform_output(COMPONENT_BATCH_OUTPUT, &result)
            .await;
        let result = transformed.unwrap_or(result);
        self.hooks.after(COMPONENT_BATCH_OUTPUT, &result).await;
        Ok(result)
    }

    async fn on_transform(
        &self,
        inputs: InputValue,
        session: Arc<dyn BaseSession>,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        let io = self
            .hooks
            .transform_stream_input(
                COMPONENT_STREAM_INPUT,
                ComponentStreamIo {
                    inputs,
                    session,
                    context: ctx.cloned(),
                },
            )
            .await;
        let io = self.hooks.before_stream(COMPONENT_STREAM_INPUT, io).await;
        let stream = self.inner.on_transform(io.inputs, io.session, ctx).await?;
        Ok(frame_stream(
            stream,
            self.hooks.clone(),
            COMPONENT_STREAM_OUTPUT,
        ))
    }

    // Python's decorator wraps only the four on_* methods; the probe surface
    // passes through untouched — forwarding is the parity.

    fn skip_trace(&self) -> bool {
        self.inner.skip_trace()
    }

    fn graph_invoker(&self) -> bool {
        self.inner.graph_invoker()
    }

    fn post_commit(&self) -> bool {
        self.inner.post_commit()
    }

    fn component_type(&self) -> &str {
        self.inner.component_type()
    }

    fn class_name(&self) -> &str {
        self.inner.class_name()
    }

    fn set_mix(&self) {
        self.inner.set_mix()
    }

    fn stream_output(&self) -> Option<Value> {
        self.inner.stream_output()
    }

    fn template_data_source_count(&self) -> Option<usize> {
        self.inner.template_data_source_count()
    }

    fn set_data_source_count(&self, n: usize) {
        self.inner.set_data_source_count(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::callback::CallbackManager;
    use crate::session::config::Config;
    use crate::session::state_traits::{ReadableState, RecoverableState, State};
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::tracer::Tracer;
    use crate::store::checkpoint::{CheckpointSession, SharedCheckpointer};
    use futures::StreamExt;
    use serde_json::Map;
    use std::sync::Mutex;

    // ---- a minimal non-node BaseSession (executable.rs's MockSession shape) ----

    /// Bare `State` (the session layer's own test-mock shape: all no-ops).
    struct PlainState;

    impl ReadableState for PlainState {
        fn get(&self, _key: &Value) -> Option<Value> {
            None
        }
        fn get_by_prefix(&self, _key: &Value, _nested_prefix: &str) -> Option<Value> {
            None
        }
    }

    impl RecoverableState for PlainState {
        fn get_state(&self) -> Map<String, Value> {
            Map::new()
        }
        fn set_state(&self, _state: Map<String, Value>) {}
    }

    impl State for PlainState {
        fn get_global(&self, _key: &Value) -> Option<Value> {
            None
        }
        fn update_global(&self, _data: Map<String, Value>) {}
        fn update_trace(&self, _span: Value) {}
        fn update(&self, _data: Map<String, Value>) -> Result<(), BaseError> {
            Ok(())
        }
        fn get(&self, _key: &Value) -> Option<Value> {
            None
        }
        fn dump(&self) -> Map<String, Value> {
            Map::new()
        }
        fn commit_cmp(&self) {}
    }

    struct PlainSession {
        session_id: String,
        workflow_id: String,
        agent_id: String,
        config: Config,
        state: Arc<PlainState>,
        callback_manager: CallbackManager,
    }

    impl PlainSession {
        fn arc() -> Arc<dyn BaseSession> {
            Arc::new(Self {
                session_id: "s1".to_string(),
                workflow_id: "wf1".to_string(),
                agent_id: "s1".to_string(),
                config: Config::new(),
                state: Arc::new(PlainState),
                callback_manager: CallbackManager::new(),
            })
        }
    }

    impl CheckpointSession for PlainSession {
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn state_map(&self) -> Map<String, Value> {
            self.state.get_state()
        }
        fn set_state_map(&self, _state: Map<String, Value>) {}
        fn update_state(&self, _data: Map<String, Value>) -> Result<(), BaseError> {
            Ok(())
        }
        fn force_delete_workflow_state(&self) -> bool {
            false
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
        fn agent_id(&self) -> &str {
            &self.agent_id
        }
    }

    impl BaseSession for PlainSession {
        // manual upcast (rust 1.75: no trait upcasting coercion)
        fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
            self
        }
        fn tracer(&self) -> Option<&Tracer> {
            None
        }
        fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
            None
        }
        fn callback_manager(&self) -> &CallbackManager {
            &self.callback_manager
        }
        fn checkpointer(&self) -> Option<&SharedCheckpointer> {
            None
        }
        fn config(&self) -> &Config {
            &self.config
        }
        fn state(&self) -> &dyn State {
            self.state.as_ref()
        }
        fn shared_state(&self) -> Arc<dyn State> {
            self.state.clone()
        }
    }

    /// The erased node session the engine actually passes into `on_*`
    /// (vertex.rs erases `Arc<NodeSession>` to `Arc<dyn BaseSession>`).
    fn node_session() -> Arc<dyn BaseSession> {
        Arc::new(NodeSession::with_id(PlainSession::arc(), "n1"))
    }

    fn items(values: Vec<Value>) -> GraphStream<Value> {
        Box::pin(futures::stream::iter(
            values
                .into_iter()
                .map(Ok::<Value, BaseError>)
                .collect::<Vec<_>>(),
        ))
    }

    // ---- ability-default contract (component.py:124-217) ----

    /// Implements nothing — every default must hold.
    struct Bare;

    #[async_trait]
    impl ComponentExecutable for Bare {}

    #[tokio::test]
    async fn ability_defaults_raise_not_implemented_with_correct_method_names() {
        // invoke's upstream message says "stream()" (copy-paste bug) — fixed
        // here per design §9.5.
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let err = e
            .on_invoke(json!({}), node_session(), None)
            .await
            .expect_err("default invoke");
        let msg = render(&err);
        assert!(
            msg.contains("is missing required method: invoke()"),
            "{msg}"
        );
        assert!(msg.contains("async fn invoke(&self,"), "{msg}");

        let err = e
            .on_stream(json!({}), node_session(), None)
            .await
            .err()
            .expect("default stream");
        assert!(render(&err).contains("is missing required method: stream()"));

        let err = e
            .on_collect(InputValue::Value(json!({})), node_session(), None)
            .await
            .expect_err("default collect");
        assert!(render(&err).contains("is missing required method: collect()"));

        let err = e
            .on_transform(InputValue::Value(json!({})), node_session(), None)
            .await
            .err()
            .expect("default transform");
        assert!(render(&err).contains("is missing required method: transform()"));
    }

    fn render(err: &GraphError) -> String {
        match err {
            GraphError::Execution(b) => b.to_string(),
            other => other.to_string(),
        }
    }

    // ---- session type-gate (component.py:95-122, verbatim reasons) ----

    #[tokio::test]
    async fn on_invoke_rejects_non_node_session_verbatim() {
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let err = e
            .on_invoke(json!({}), PlainSession::arc(), None)
            .await
            .expect_err("gate");
        let msg = render(&err);
        assert!(
            msg.ends_with(
                "workflow inner orchestration error, error='session type must be NodeSession when on_invoke'"
            ),
            "was: {msg}"
        );
    }

    #[tokio::test]
    async fn on_stream_and_on_collect_reject_non_node_session_verbatim() {
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let err = e
            .on_stream(json!({}), PlainSession::arc(), None)
            .await
            .err()
            .expect("gate");
        assert!(render(&err).contains("session type must be NodeSession when on_stream"));

        let err = e
            .on_collect(InputValue::Value(json!({})), PlainSession::arc(), None)
            .await
            .expect_err("gate");
        assert!(render(&err).contains("session type must be NodeSession when on_collect"));
    }

    #[tokio::test]
    async fn on_transform_rejects_non_node_session_with_upstreams_variant_wording() {
        // component.py:119 — "session is not NodeSession" (not "type must be").
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let err = e
            .on_transform(InputValue::Value(json!({})), PlainSession::arc(), None)
            .await
            .err()
            .expect("gate");
        let msg = render(&err);
        assert!(
            msg.ends_with(
                "workflow inner orchestration error, error='session is not NodeSession when on_transform'"
            ),
            "was: {msg}"
        );
    }

    // ---- wrapping-hook dispatch (component.py:99/106/114/121) ----

    /// Records every ability call it receives.
    struct RecordingComp {
        seen: Mutex<Vec<(&'static str, Value, bool, Option<Value>)>>,
    }

    impl RecordingComp {
        fn new() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
            }
        }
        fn record(
            &self,
            ability: &'static str,
            inputs: Value,
            session: &NodeSessionApi,
            ctx: Option<&Value>,
        ) {
            self.seen
                .lock()
                .unwrap()
                .push((ability, inputs, session.stream_mode(), ctx.cloned()));
        }
    }

    #[async_trait]
    impl ComponentExecutable for RecordingComp {
        async fn invoke(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            self.record("invoke", inputs, &session, ctx);
            Ok(json!({"ability": "invoke"}))
        }
        async fn stream(
            &self,
            inputs: Value,
            session: NodeSessionApi,
            ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            self.record("stream", inputs, &session, ctx);
            Ok(items(vec![json!({"i": 1}), json!({"i": 2})]))
        }
        async fn collect(
            &self,
            inputs: InputValue,
            session: NodeSessionApi,
            ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let inputs = match inputs {
                InputValue::Value(v) => v,
                _ => json!({"stream": true}),
            };
            self.record("collect", inputs, &session, ctx);
            Ok(json!({"ability": "collect"}))
        }
        async fn transform(
            &self,
            inputs: InputValue,
            session: NodeSessionApi,
            ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let inputs = match inputs {
                InputValue::Value(v) => v,
                _ => json!({"stream": true}),
            };
            self.record("transform", inputs, &session, ctx);
            Ok(items(vec![json!({"t": 1})]))
        }
    }

    #[tokio::test]
    async fn on_invoke_dispatches_through_dyn_executable_with_batch_session() {
        // The vtable test: the engine holds Arc<dyn Executable>; the blanket
        // must land on the wrapping hooks, not Executable's defaults.
        let comp = Arc::new(RecordingComp::new());
        let e: Arc<dyn Executable> = comp.clone();
        let out = e
            .on_invoke(json!({"a": 1}), node_session(), Some(&json!({"c": 2})))
            .await
            .expect("invoke");
        assert_eq!(out, json!({"ability": "invoke"}));
        let seen = comp.seen.lock().unwrap();
        let (ability, inputs, stream_mode, ctx) = &seen[0];
        assert_eq!(*ability, "invoke");
        assert_eq!(inputs, &json!({"a": 1})); // Session(session, False)
        assert!(!stream_mode);
        assert_eq!(*ctx, Some(json!({"c": 2})));
    }

    #[tokio::test]
    async fn on_stream_dispatches_with_batch_flag_and_yields_items() {
        let comp = Arc::new(RecordingComp::new());
        let e: Arc<dyn Executable> = comp.clone();
        let mut stream = e
            .on_stream(json!({}), node_session(), None)
            .await
            .expect("stream");
        let first = stream.next().await.expect("item").expect("ok");
        assert_eq!(first, json!({"i": 1}));
        assert!(!comp.seen.lock().unwrap()[0].2); // stream_mode == false
    }

    #[tokio::test]
    async fn on_collect_and_on_transform_dispatch_with_stream_mode_sessions() {
        let comp = Arc::new(RecordingComp::new());
        let e: Arc<dyn Executable> = comp.clone();
        let out = e
            .on_collect(InputValue::Value(json!({"in": 1})), node_session(), None)
            .await
            .expect("collect");
        assert_eq!(out, json!({"ability": "collect"}));
        assert!(comp.seen.lock().unwrap()[0].2); // Session(session, True)

        let mut stream = e
            .on_transform(InputValue::Value(json!({"in": 1})), node_session(), None)
            .await
            .expect("transform");
        let item = stream.next().await.expect("item").expect("ok");
        assert_eq!(item, json!({"t": 1}));
        assert!(comp.seen.lock().unwrap()[1].2); // Session(session, True)
    }

    // ---- probe forwarding through the blanket ----

    struct ProbeComp;

    #[async_trait]
    impl ComponentExecutable for ProbeComp {
        fn skip_trace(&self) -> bool {
            true
        }
        fn graph_invoker(&self) -> bool {
            true
        }
        fn post_commit(&self) -> bool {
            false
        }
        fn component_type(&self) -> &str {
            "probe"
        }
        fn class_name(&self) -> &str {
            "ProbeComp"
        }
        fn stream_output(&self) -> Option<Value> {
            Some(json!({"o": 1}))
        }
    }

    #[test]
    fn blanket_forwards_probe_overrides_through_dyn_executable() {
        let e: Arc<dyn Executable> = Arc::new(ProbeComp);
        assert!(e.skip_trace());
        assert!(e.graph_invoker());
        assert!(!e.post_commit());
        assert_eq!(e.component_type(), "probe");
        assert_eq!(e.class_name(), "ProbeComp");
        assert_eq!(e.stream_output(), Some(json!({"o": 1})));
        // Defaults for the un-overridden probes.
        assert_eq!(e.template_data_source_count(), None);
    }

    // ---- ComponentComposable (component.py:235-269) ----

    #[derive(Clone)]
    struct FullComp;

    #[async_trait]
    impl ComponentExecutable for FullComp {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }
    }

    impl ComponentComposable for FullComp {
        fn to_executable(&self) -> Arc<dyn Executable> {
            // The self-executable default's static analogue (module docs).
            Arc::new(self.clone())
        }
    }

    impl WorkflowComponent for FullComp {}

    #[test]
    fn add_component_default_registers_the_executable() {
        let comp = FullComp;
        let mut graph = crate::graph::PregelGraph::new();
        let dyn_graph: &mut dyn Graph = &mut graph;
        comp.add_component(dyn_graph, "c1", false).expect("add");
        assert!(dyn_graph.get_nodes().contains_key("c1"));
        // wait_for_all variant takes the same registration path.
        comp.add_component(dyn_graph, "c2", true).expect("add");
        assert!(dyn_graph.get_nodes().contains_key("c2"));
    }

    #[test]
    fn to_executable_spawns_a_dispatchable_executable() {
        // FullComp's to_executable yield runs through the blanket (the
        // composition-time conversion the design prescribes).
        let comp = FullComp;
        let e = ComponentComposable::to_executable(&comp);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let out = rt
            .block_on(e.on_invoke(json!({"x": 1}), node_session(), None))
            .expect("invoke");
        assert_eq!(out, json!({"x": 1}));
    }

    // ---- with_callbacks (component.py:22-73) ----

    /// Records every hook stage firing, with scripted transforms.
    struct RecordingHooks {
        log: Mutex<Vec<String>>,
        replace_batch_input: Option<Value>,
        replace_stream_input: Option<Value>,
        replace_output: Option<Value>,
    }

    impl RecordingHooks {
        fn identity() -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(Vec::new()),
                replace_batch_input: None,
                replace_stream_input: None,
                replace_output: None,
            })
        }
        fn replacing() -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(Vec::new()),
                replace_batch_input: Some(json!({"replaced": true})),
                replace_stream_input: Some(json!({"replaced": true})),
                replace_output: Some(json!({"out": "rewritten"})),
            })
        }
        fn push(&self, stage: &str, event: &str) {
            self.log.lock().unwrap().push(format!("{stage}:{event}"));
        }
    }

    #[async_trait]
    impl ComponentHooks for RecordingHooks {
        async fn transform_batch_input(&self, event: &str, io: &ComponentIo<'_>) -> Option<Value> {
            self.push("transform_input", event);
            assert!(io.inputs.is_object()); // the payload view is wired
            self.replace_batch_input.clone()
        }
        async fn before_batch(&self, event: &str, _io: &ComponentIo<'_>) {
            self.push("before", event);
        }
        async fn transform_stream_input(
            &self,
            event: &str,
            mut io: ComponentStreamIo,
        ) -> ComponentStreamIo {
            self.push("transform_input", event);
            if let Some(v) = &self.replace_stream_input {
                io.inputs = InputValue::Value(v.clone());
            }
            io
        }
        async fn before_stream(&self, event: &str, io: ComponentStreamIo) -> ComponentStreamIo {
            self.push("before", event);
            io
        }
        async fn transform_output(&self, event: &str, output: &Value) -> Option<Value> {
            self.push("transform_output", event);
            let _ = output;
            self.replace_output.clone()
        }
        async fn after(&self, event: &str, output: &Value) {
            self.push("after", event);
            // after observes the ALREADY transformed output.
            if self.replace_output.is_some() {
                assert_eq!(output, &json!({"out": "rewritten"}));
            }
        }
    }

    /// A directly-implemented Executable recording its own invocation.
    struct InnerExec {
        log: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Executable for InnerExec {
        async fn on_invoke(
            &self,
            inputs: Value,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<Value, GraphError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("inner:invoke:{inputs}"));
            Ok(json!({"inner": true}))
        }
        async fn on_stream(
            &self,
            inputs: Value,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, GraphError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("inner:stream:{inputs}"));
            Ok(items(vec![json!({"i": 1}), json!({"i": 2})]))
        }
        async fn on_collect(
            &self,
            inputs: InputValue,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<Value, GraphError> {
            let v = match inputs {
                InputValue::Value(v) => v,
                _ => json!({}),
            };
            self.log.lock().unwrap().push(format!("inner:collect:{v}"));
            Ok(json!({"collected": v}))
        }
        async fn on_transform(
            &self,
            inputs: InputValue,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, GraphError> {
            let v = match inputs {
                InputValue::Value(v) => v,
                _ => json!({}),
            };
            self.log
                .lock()
                .unwrap()
                .push(format!("inner:transform:{v}"));
            Ok(items(vec![json!({"t": 1})]))
        }
        fn class_name(&self) -> &str {
            "InnerExec"
        }
        fn skip_trace(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn with_callbacks_invoke_fires_stages_in_python_composition_order() {
        // Python order: transform_io(outer) → emit_before(inner) → ability →
        // transform_output → emit_after — decorator.py:647-661/665+.
        let inner = Arc::new(InnerExec {
            log: Mutex::new(Vec::new()),
        });
        let hooks = RecordingHooks::replacing();
        let e = with_callbacks(inner.clone(), hooks.clone());
        let out = e
            .on_invoke(json!({"a": 1}), node_session(), None)
            .await
            .expect("invoke");
        // The replaced output wins.
        assert_eq!(out, json!({"out": "rewritten"}));
        // The replaced input reached the inner executable.
        assert_eq!(
            inner.log.lock().unwrap()[0],
            "inner:invoke:{\"replaced\":true}"
        );
        assert_eq!(
            hooks.log.lock().unwrap().clone(),
            vec![
                format!("transform_input:{COMPONENT_BATCH_INPUT}"),
                format!("before:{COMPONENT_BATCH_INPUT}"),
                format!("transform_output:{COMPONENT_BATCH_OUTPUT}"),
                format!("after:{COMPONENT_BATCH_OUTPUT}"),
            ]
        );
    }

    #[tokio::test]
    async fn with_callbacks_stream_fires_output_stages_per_item() {
        let inner = Arc::new(InnerExec {
            log: Mutex::new(Vec::new()),
        });
        let hooks = RecordingHooks::replacing();
        let e = with_callbacks(inner.clone(), hooks.clone());
        let mut stream = e
            .on_stream(json!({}), node_session(), None)
            .await
            .expect("stream");
        let first = stream.next().await.expect("item").expect("ok");
        let second = stream.next().await.expect("item").expect("ok");
        // Per-item transform_output replaces every frame.
        assert_eq!(first, json!({"out": "rewritten"}));
        assert_eq!(second, json!({"out": "rewritten"}));
        assert_eq!(
            hooks.log.lock().unwrap().clone(),
            vec![
                format!("transform_input:{COMPONENT_BATCH_INPUT}"),
                format!("before:{COMPONENT_BATCH_INPUT}"),
                format!("transform_output:{COMPONENT_STREAM_OUTPUT}"),
                format!("after:{COMPONENT_STREAM_OUTPUT}"),
                format!("transform_output:{COMPONENT_STREAM_OUTPUT}"),
                format!("after:{COMPONENT_STREAM_OUTPUT}"),
            ]
        );
    }

    #[tokio::test]
    async fn with_callbacks_collect_and_transform_use_stream_input_events() {
        let inner = Arc::new(InnerExec {
            log: Mutex::new(Vec::new()),
        });
        let hooks = RecordingHooks::replacing();
        let e = with_callbacks(inner.clone(), hooks.clone());
        let out = e
            .on_collect(InputValue::Value(json!({"in": 1})), node_session(), None)
            .await
            .expect("collect");
        assert_eq!(out, json!({"out": "rewritten"}));
        // The replaced stream input reached the inner.
        assert_eq!(
            inner.log.lock().unwrap()[0],
            "inner:collect:{\"replaced\":true}"
        );
        assert_eq!(
            hooks.log.lock().unwrap().clone(),
            vec![
                format!("transform_input:{COMPONENT_STREAM_INPUT}"),
                format!("before:{COMPONENT_STREAM_INPUT}"),
                format!("transform_output:{COMPONENT_BATCH_OUTPUT}"),
                format!("after:{COMPONENT_BATCH_OUTPUT}"),
            ]
        );

        let mut stream = e
            .on_transform(InputValue::Value(json!({"in": 1})), node_session(), None)
            .await
            .expect("transform");
        let item = stream.next().await.expect("item").expect("ok");
        assert_eq!(item, json!({"out": "rewritten"}));
        assert_eq!(
            inner.log.lock().unwrap()[1],
            "inner:transform:{\"replaced\":true}"
        );
    }

    #[tokio::test]
    async fn no_component_hooks_are_the_identity() {
        // Python's framework-unavailable path (component.py:68-73) and the
        // default hook bodies: every stage a pass-through.
        let inner = Arc::new(InnerExec {
            log: Mutex::new(Vec::new()),
        });
        let e = with_callbacks(inner.clone(), Arc::new(NoComponentHooks));
        let out = e
            .on_invoke(json!({"a": 1}), node_session(), None)
            .await
            .expect("invoke");
        assert_eq!(out, json!({"inner": true}));
        assert_eq!(inner.log.lock().unwrap()[0], "inner:invoke:{\"a\":1}");

        let mut stream = e
            .on_stream(json!({}), node_session(), None)
            .await
            .expect("stream");
        let first = stream.next().await.expect("item").expect("ok");
        assert_eq!(first, json!({"i": 1}));
    }

    #[tokio::test]
    async fn identity_hooks_default_bodies_pass_everything_through() {
        // The default trait bodies themselves (a bare impl, no overrides).
        struct Defaults;
        #[async_trait]
        impl ComponentHooks for Defaults {}
        let inner = Arc::new(InnerExec {
            log: Mutex::new(Vec::new()),
        });
        let e = with_callbacks(inner, Arc::new(Defaults));
        let out = e
            .on_collect(InputValue::Value(json!({"in": 1})), node_session(), None)
            .await
            .expect("collect");
        assert_eq!(out, json!({"collected": {"in": 1}}));
    }

    #[test]
    fn with_callbacks_forwards_the_probe_surface_untouched() {
        // Python's decorator wraps only the on_* methods.
        let inner = Arc::new(InnerExec {
            log: Mutex::new(Vec::new()),
        });
        let e = with_callbacks(inner, RecordingHooks::identity());
        assert_eq!(e.class_name(), "InnerExec");
        assert!(e.skip_trace());
        assert!(!e.graph_invoker()); // Executable default, forwarded
    }

    #[test]
    fn the_component_probes_default_to_none() {
        // The `isinstance` replacements (C32.2 for the loop pair, C37 for the
        // visualizer's three). A component that overrides none of them —
        // [`Start`](crate::workflow::components::flow::Start) — is what the
        // visualizer's `else` arm calls a plain node (`drawable.py:79-80`).
        let start = crate::workflow::components::flow::Start;
        assert!(start.as_loop_component().is_none());
        assert!(start.as_loop_break_component().is_none());
        assert!(start.as_sub_workflow_component().is_none());
        assert!(start.as_branch_component().is_none());
        assert!(start.as_intent_detection_component().is_none());
    }
}
