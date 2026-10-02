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
//! | `_task_group_scope` (119-129) | — | C28 (direct-execution task scope) |
//! | `card` property (132) | [`Workflow::card`] | |
//! | `set_start_comp` (136-167) | [`Workflow::set_start_comp`] | |
//! | `add_workflow_comp` (169-217) | [`Workflow::add_workflow_comp`] | kwargs → [`AddWorkflowCompArgs`] |
//! | `set_end_comp` (219-277) | [`Workflow::set_end_comp`] | response_mode translation |
//! | `add_connection` (279-293) | [`Workflow::add_connection`] | `str \| list[str]` → [`EdgeSource`] |
//! | `add_stream_connection` (295-309) | [`Workflow::add_stream_connection`] | |
//! | `add_conditional_connection` (311-326) | [`Workflow::add_conditional_connection`] | |
//! | `invoke`/`stream` (330+) | — | C28 |
//!
//! ## Divergences from Python
//!
//! - **`_WorkflowMeta` (workflow.py:73-95) is not ported**: the metaclass
//!   wraps *every* public method of *every* `Workflow` subclass in
//!   task-group + `_validate_or_set_card` AOP — implicit cross-cutting the
//!   design rejects (§8.3: no metaclass magic). Task-scoping arrives
//!   explicitly with C28's `invoke`/`stream`; `Workflow` here is not
//!   subclassable-AOP'd, and the runner-level event emission lands in the
//!   runner phase.
//! - **`ComponentComposable | Executable` union** (facade `add_workflow_comp`
//!   hint): collapsed to `&dyn ComponentComposable`. The engine path calls
//!   `add_component` (a `ComponentComposable` method); Python would
//!   `AttributeError` on a bare `Executable` anyway.
//! - **`_is_streaming` is set-once** — Python sets it `True` inside the
//!   `response_mode == "streaming"` branch and has no reset path; repeated
//!   `set_end_comp` calls with a non-streaming mode don't clear it. Faithful.
//! - Chaining returns `Result<&mut Self, BaseError>` — Python raises, Rust
//!   propagates (no-panic rule).

use serde_json::Value;

use crate::common::exception::BaseError;
use crate::graph::io::ComponentAbility;
use crate::graph::{EdgeSource, Router};
use crate::workflow::base::WorkflowCard;
use crate::workflow::components::ComponentComposable;
use crate::workflow::config::WorkflowConfig;
use crate::workflow::engine::{AddWorkflowCompArgs, BaseWorkflow};

/// A directed graph of components that process data (Python `Workflow`,
/// workflow.py:98).
///
/// Construction is **incremental dual-write** (增量双写): every call below
/// writes both the Pregel graph and the workflow spec (plus the stream-actor
/// registry for stream edges) — see [`BaseWorkflow`]. `invoke`/`stream`/compile
/// arrive in C28; until then the built graph is reachable via
/// [`Workflow::internal_mut`].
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
        self.internal.add_workflow_comp(comp_id, workflow_comp, args)?;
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
        let wait_for_all =
            comp_ability.contains(&ComponentAbility::Collect) || comp_ability.contains(&ComponentAbility::Transform);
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
        self.internal.add_workflow_comp(end_comp_id, component, args)?;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::base::Graph;
    use crate::graph::executable::Executable;
    use crate::graph::pregel::router::FnSelector;
    use serde_json::json;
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
            spec.comp_configs["s"].io_configs.as_ref().unwrap().inputs_schema,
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
            assert_eq!(spec_of(&wf).comp_configs["e"].abilities, case.want, "case {i}");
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
        wf.set_end_comp(
            "e1",
            &comp,
            None,
            None,
            None,
            None,
            Some("streaming"),
            None,
        )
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
}
