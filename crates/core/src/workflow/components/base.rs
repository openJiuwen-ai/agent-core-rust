//! Component base types — Rust port of
//! `openjiuwen/core/workflow/components/base.py` (v0.1.19, 57 lines).
//!
//! [`ComponentAbility`] is **re-exported from [`crate::graph::io`]** (C15):
//! Python defines it here, but `graph/vertex.py` imports it backwards across
//! the package boundary and the Rust arch gate (`graph` ↛ `workflow`) forbids
//! that edge — the executing-surface definition lives in `graph`, this module
//! re-exports it (Python's import direction, inverted; the same arrangement
//! as `workflow::config`).
//!
//! # Dead-code note
//!
//! `ComponentState` has **zero instantiations** upstream (grep across
//! `openjiuwen.core`, v0.1.19) — it is schema only. Ported as-is (the TSV row
//! covers base.py fully) with the bare-`Enum` field held as a [`Value`]:
//! Python's `status: Enum` cannot name which enum, and no caller exists to
//! constrain it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::graph::io::ComponentAbility;

// ---- WorkflowComponentMetadata (base.py:42-45) ----

/// Node identity metadata a component carries into its config (Python
/// `WorkflowComponentMetadata`, base.py:42).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowComponentMetadata {
    pub node_id: String,
    pub node_type: String,
    pub node_name: String,
}

// ---- ComponentConfig (base.py:49-51) ----

/// Base config of a workflow component (Python `ComponentConfig`, base.py:49).
///
/// Python's dataclass *inheritance* (`LLMCompConfig(ComponentConfig)`,
/// llm_comp.py:377) becomes composition in Rust: subclass configs embed this
/// struct (`#[serde(flatten)] pub base: ComponentConfig` is the intended
/// shape when C33 ports them).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ComponentConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<WorkflowComponentMetadata>,
}

// ---- ComponentState (base.py:54-57) ----

/// A component's execution-state marker (Python `ComponentState`, base.py:54).
/// Unused upstream (see module docs); `status` holds whatever enum member a
/// future caller supplies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentState {
    pub comp_id: String,
    pub status: Value,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn metadata_serde_roundtrips_snake_case() {
        let m = WorkflowComponentMetadata {
            node_id: "n1".to_string(),
            node_type: "llm".to_string(),
            node_name: "My Node".to_string(),
        };
        let v = serde_json::to_value(&m).expect("ser");
        assert_eq!(
            v,
            json!({"node_id": "n1", "node_type": "llm", "node_name": "My Node"})
        );
        let back: WorkflowComponentMetadata = serde_json::from_value(v).expect("de");
        assert_eq!(back, m);
    }

    #[test]
    fn component_config_metadata_defaults_none() {
        // dataclass field(default=None) — absent and null both mean None.
        let cfg: ComponentConfig = serde_json::from_value(json!({})).expect("de");
        assert_eq!(cfg.metadata, None);
        let cfg: ComponentConfig = serde_json::from_value(json!({"metadata": null})).expect("de");
        assert_eq!(cfg.metadata, None);
        assert_eq!(serde_json::to_value(&ComponentConfig::default()).unwrap(), json!({}));

        let cfg: ComponentConfig = serde_json::from_value(json!({
            "metadata": {"node_id": "a", "node_type": "b", "node_name": "c"}
        }))
        .expect("de");
        assert_eq!(
            cfg.metadata,
            Some(WorkflowComponentMetadata {
                node_id: "a".to_string(),
                node_type: "b".to_string(),
                node_name: "c".to_string(),
            })
        );
    }

    #[test]
    fn component_state_holds_wire_status() {
        // Python `status: Enum` (bare, no instantiations upstream) — the
        // serde value is whatever enum member a caller supplies.
        let s = ComponentState {
            comp_id: "n1".to_string(),
            status: json!("RUNNING"),
        };
        let v = serde_json::to_value(&s).expect("ser");
        assert_eq!(v, json!({"comp_id": "n1", "status": "RUNNING"}));
        let back: ComponentState = serde_json::from_value(v).expect("de");
        assert_eq!(back, s);
    }
}
