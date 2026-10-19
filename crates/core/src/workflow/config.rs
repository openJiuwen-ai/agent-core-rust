//! Workflow config — Rust port of `openjiuwen/core/workflow/workflow_config.py`
//! (v0.1.19).
//!
//! `CompIOConfig`/`ExceptionConfig`/`NodeSpec` are **re-exported from
//! [`crate::graph::io`]** (C15): Python defines them here but `graph/vertex.py`
//! imports them backwards across the package boundary, and the Rust arch gate
//! forbids that edge — the execution-consumed definitions live in `graph`, the
//! workflow layer re-exports (Python's import direction, inverted).
//!
//! `WorkflowSpec` is the *typed* spec (the Java-opaque `Value`-map skeleton
//! this file replaces is gone): insertion-ordered [`IndexMap`]s preserve the
//! dict-iteration order Python observes, and the struct implements
//! [`crate::graph::stream_topology::StreamTopology`] so the graph-side actor
//! manager can read the streaming geometry without `graph` → `workflow`
//! reaching backwards (design §5.4 D1-2).
//!
//! # Divergences from Python
//!
//! - pydantic validates `workflow_max_nesting_depth` at construction
//!   (`ge=0, le=10` → `ValidationError`); Rust clamps in
//!   [`WorkflowConfig::set_workflow_max_nesting_depth`] and cannot police
//!   struct-literal construction (pub-field idiom shared with the rest of the
//!   port). Deserialization accepts out-of-range values as-is.
//! - `NodeSpec.io_configs`/`stream_io_configs` serialize `null` in Python's
//!   `model_dump` but are skipped here (C15 decision, unchanged).

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::graph::io::ComponentAbility;
use crate::graph::stream_topology::StreamTopology;
use crate::workflow::base::WorkflowCard;

pub use crate::graph::io::{CompIOConfig, ExceptionConfig, NodeSpec};

// ---- WorkflowSpec (workflow_config.py:49) ----

/// Complete specification of a workflow structure (Python `WorkflowSpec`).
///
/// Fields are public: the workflow engine (`_workflow.py`) mutates them
/// in place while components register (`edges[source].append(target)` etc.,
/// C24). Maps are [`IndexMap`] — Python dicts are insertion-ordered.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkflowSpec {
    /// Regular data flow edges (source → [targets]).
    #[serde(default)]
    pub edges: IndexMap<String, Vec<String>>,
    /// Streaming data flow edges (source → [targets]).
    #[serde(default)]
    pub stream_edges: IndexMap<String, Vec<String>>,
    /// Configuration for each component in the workflow.
    #[serde(default)]
    pub comp_configs: IndexMap<String, NodeSpec>,
    /// CNF source groups for streaming consumers, keyed by
    /// `"{producer_id}-{ability}"` groups per consumer (★ the field the Java
    /// port lost; C25's `complete_stream_source_groups` fills it).
    #[serde(default)]
    pub stream_source_groups: IndexMap<String, Vec<Vec<String>>>,
    #[serde(default)]
    pub start_nodes: Vec<String>,
}

impl StreamTopology for WorkflowSpec {
    fn stream_edges(&self) -> &IndexMap<String, Vec<String>> {
        &self.stream_edges
    }

    /// Python `workflow_spec.comp_configs[node_id].abilities` — `None` when
    /// the node has no component config (Python `KeyError`s at the manager;
    /// the manager converts to the typed error).
    fn node_abilities(&self, node_id: &str) -> Option<&[ComponentAbility]> {
        self.comp_configs.get(node_id).map(|n| n.abilities.as_slice())
    }

    fn stream_source_groups(&self) -> &IndexMap<String, Vec<Vec<String>>> {
        &self.stream_source_groups
    }
}

// ---- WorkflowConfig (workflow_config.py:74) ----

/// Workflow configuration (Python `WorkflowConfig`): the card, the optional
/// structural spec (defaulting to an empty one), and the max sub-workflow
/// nesting depth.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkflowConfig {
    /// Required upstream (pydantic `card: WorkflowCard` with no default) —
    /// [`WorkflowConfig::new`] is the constructor.
    pub card: WorkflowCard,
    /// Python `Optional[WorkflowSpec] = Field(default_factory=WorkflowSpec)`:
    /// defaults to an *empty* spec, and `None` is a legal value.
    #[serde(default = "default_spec")]
    pub spec: Option<WorkflowSpec>,
    /// Max sub-workflow nesting depth; Python clamps via `ge=0, le=10`
    /// validation (see module doc for the Rust divergence).
    #[serde(default = "default_nesting_depth")]
    pub workflow_max_nesting_depth: i32,
}

fn default_spec() -> Option<WorkflowSpec> {
    Some(WorkflowSpec::default())
}

fn default_nesting_depth() -> i32 {
    5
}

impl WorkflowConfig {
    /// Python `WorkflowConfig(card=...)` — the card is required.
    pub fn new(card: WorkflowCard) -> Self {
        Self {
            card,
            spec: default_spec(),
            workflow_max_nesting_depth: default_nesting_depth(),
        }
    }

    pub fn workflow_max_nesting_depth(&self) -> i32 {
        self.workflow_max_nesting_depth
    }

    /// Clamp to `[0, 10]` (Python validates `ge=0, le=10` and raises — Rust
    /// normalizes, see module doc).
    pub fn set_workflow_max_nesting_depth(&mut self, depth: i32) {
        self.workflow_max_nesting_depth = depth.clamp(0, 10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spec_defaults_are_empty() {
        let spec = WorkflowSpec::default();
        assert!(spec.edges.is_empty());
        assert!(spec.stream_edges.is_empty());
        assert!(spec.comp_configs.is_empty());
        assert!(spec.stream_source_groups.is_empty());
        assert!(spec.start_nodes.is_empty());
    }

    #[test]
    fn spec_serde_roundtrips_snake_case() {
        // Python model_dump wire shape: snake_case keys, insertion order.
        let mut spec = WorkflowSpec::default();
        spec.edges.insert("s".to_string(), vec!["t".to_string()]);
        spec.stream_edges
            .insert("p".to_string(), vec!["c".to_string()]);
        spec.comp_configs.insert(
            "p".to_string(),
            NodeSpec {
                abilities: vec![ComponentAbility::Stream],
                ..NodeSpec::default()
            },
        );
        spec.stream_source_groups.insert(
            "c".to_string(),
            vec![vec!["p-stream".to_string()]],
        );
        spec.start_nodes = vec!["s".to_string()];

        let v = serde_json::to_value(&spec).expect("ser");
        assert_eq!(
            v,
            json!({
                "edges": {"s": ["t"]},
                "stream_edges": {"p": ["c"]},
                "comp_configs": {"p": {"abilities": ["stream"], "max_retries": 0, "timeout": 0.0}},
                "stream_source_groups": {"c": [["p-stream"]]},
                "start_nodes": ["s"]
            })
        );
        let back: WorkflowSpec = serde_json::from_value(v).expect("de");
        assert_eq!(back, spec);
    }

    #[test]
    fn spec_serde_defaults_fill_missing_fields() {
        let spec: WorkflowSpec = serde_json::from_value(json!({})).expect("de");
        assert_eq!(spec, WorkflowSpec::default());
    }

    #[test]
    fn spec_implements_stream_topology() {
        // The graph-side manager reads the spec through this trait (C19).
        let mut spec = WorkflowSpec::default();
        spec.stream_edges
            .insert("p".to_string(), vec!["c".to_string()]);
        spec.comp_configs.insert(
            "p".to_string(),
            NodeSpec {
                abilities: vec![ComponentAbility::Stream],
                ..NodeSpec::default()
            },
        );
        spec.stream_source_groups.insert(
            "c".to_string(),
            vec![vec!["p-stream".to_string(), "q-transform".to_string()]],
        );

        let topo: &dyn StreamTopology = &spec;
        assert_eq!(
            topo.stream_edges().get("p").map(Vec::as_slice),
            Some(&["c".to_string()][..])
        );
        assert_eq!(
            topo.node_abilities("p"),
            Some(&[ComponentAbility::Stream][..])
        );
        // Missing comp config → None (Python KeyErrors; manager types it).
        assert!(topo.node_abilities("missing").is_none());
        assert_eq!(
            topo.stream_source_groups().get("c"),
            Some(&vec![vec!["p-stream".to_string(), "q-transform".to_string()]])
        );
    }

    #[test]
    fn config_defaults_match_pydantic() {
        let cfg = WorkflowConfig::new(WorkflowCard::default());
        // spec: Optional[WorkflowSpec] = Field(default_factory=WorkflowSpec).
        assert_eq!(cfg.spec, Some(WorkflowSpec::default()));
        // workflow_max_nesting_depth: int = Field(default=5, ge=0, le=10).
        assert_eq!(cfg.workflow_max_nesting_depth(), 5);
    }

    #[test]
    fn config_setters_clamp_nesting_depth() {
        let mut cfg = WorkflowConfig::new(WorkflowCard::default());
        cfg.set_workflow_max_nesting_depth(-1);
        assert_eq!(cfg.workflow_max_nesting_depth(), 0);
        cfg.set_workflow_max_nesting_depth(99);
        assert_eq!(cfg.workflow_max_nesting_depth(), 10);
        cfg.set_workflow_max_nesting_depth(7);
        assert_eq!(cfg.workflow_max_nesting_depth(), 7);
    }

    #[test]
    fn config_serde_requires_card_and_defaults_the_rest() {
        // card is required upstream; spec/depth default.
        let cfg: WorkflowConfig =
            serde_json::from_value(json!({"card": {"name": "wf"}})).expect("de");
        assert_eq!(cfg.card.name, "wf");
        assert_eq!(cfg.spec, Some(WorkflowSpec::default()));
        assert_eq!(cfg.workflow_max_nesting_depth, 5);

        // Missing card → error (pydantic ValidationError counterpart).
        assert!(serde_json::from_value::<WorkflowConfig>(json!({})).is_err());

        // spec: None round-trips (Optional upstream).
        let cfg: WorkflowConfig = serde_json::from_value(
            json!({"card": {"name": "wf"}, "spec": null}),
        )
        .expect("de");
        assert!(cfg.spec.is_none());
    }
}
