//! Stream topology — the workflow spec's streaming geometry, read as a trait.
//!
//! Python's manager takes the live `WorkflowSpec` directly
//! (`manager.py:28-30`: `workflow_spec.stream_edges` / `comp_configs` /
//! `stream_source_groups`). The arch gate forbids `crate::graph` from
//! referencing `crate::workflow`, so the concrete spec (phase 6, C22) exposes
//! its streaming surface through this trait and the manager
//! ([`crate::graph::stream_actor::manager::StreamActorManager`]) stays
//! workflow-agnostic (design §5.4 D1-2 / §6.1; the trait is pulled forward
//! from C22 with C19).
//!
//! # Field semantics (design §11.2)
//!
//! - `stream_edges` — producer id → consumer ids. The list order is the
//!   declared edge order; `produce` visits consumers in it.
//! - node abilities — a node's declared [`ComponentAbility`] set; the manager
//!   intersects it with stream-in (consumer) / stream-out (producer) abilities.
//! - `stream_source_groups` — consumer id → declared CNF source groups, each a
//!   list of `"{producer_id}-{ability}"` keys. ★ The field the Java port lost;
//!   absent groups default to one singleton group per source key (manager
//!   construction).

use indexmap::IndexMap;

use crate::graph::io::ComponentAbility;

/// The streaming-surface view of a workflow spec (Python `WorkflowSpec`, the
/// three fields `manager.py` reads).
///
/// Maps are [`IndexMap`] — Python dicts are insertion-ordered and the manager
///'s default source-group construction sorts keys explicitly, so the trait
/// preserves declaration order where Python observes it.
pub trait StreamTopology {
    /// Python `workflow_spec.stream_edges` — producer id → consumer ids.
    fn stream_edges(&self) -> &IndexMap<String, Vec<String>>;

    /// Python `workflow_spec.comp_configs[node_id].abilities` — `None` when
    /// the node has no component config (Python `KeyError`s at the manager;
    /// the manager converts to the typed error).
    fn node_abilities(&self, node_id: &str) -> Option<&[ComponentAbility]>;

    /// Python `workflow_spec.stream_source_groups` — consumer id → declared
    /// source groups (each a list of `"{producer_id}-{ability}"` keys).
    fn stream_source_groups(&self) -> &IndexMap<String, Vec<Vec<String>>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The minimal spec the manager tests also use — the trait is pure data
    /// access, so the coverage that matters runs through the manager.
    struct Spec {
        edges: IndexMap<String, Vec<String>>,
        abilities: IndexMap<String, Vec<ComponentAbility>>,
        groups: IndexMap<String, Vec<Vec<String>>>,
    }

    impl StreamTopology for Spec {
        fn stream_edges(&self) -> &IndexMap<String, Vec<String>> {
            &self.edges
        }
        fn node_abilities(&self, node_id: &str) -> Option<&[ComponentAbility]> {
            self.abilities.get(node_id).map(Vec::as_slice)
        }
        fn stream_source_groups(&self) -> &IndexMap<String, Vec<Vec<String>>> {
            &self.groups
        }
    }

    #[test]
    fn topology_accessors_pass_through() {
        let mut edges = IndexMap::new();
        edges.insert("p".to_string(), vec!["c".to_string()]);
        let mut abilities = IndexMap::new();
        abilities.insert("p".to_string(), vec![ComponentAbility::Stream]);
        abilities.insert("c".to_string(), vec![ComponentAbility::Collect]);
        let mut groups = IndexMap::new();
        groups.insert(
            "c".to_string(),
            vec![vec!["p-stream".to_string(), "q-transform".to_string()]],
        );
        let spec = Spec {
            edges,
            abilities,
            groups,
        };
        assert_eq!(spec.stream_edges().get("p").map(Vec::as_slice), Some(&["c".to_string()][..]));
        assert_eq!(
            spec.node_abilities("c"),
            Some(&[ComponentAbility::Collect][..])
        );
        assert!(spec.node_abilities("missing").is_none());
        assert_eq!(spec.stream_source_groups().len(), 1);
    }
}
