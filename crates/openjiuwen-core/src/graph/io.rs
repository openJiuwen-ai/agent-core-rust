//! Graph-layer execution-surface types: the component ability vocabulary and
//! the node spec the vertex engine reads (design §2.2 "D1", §5.2, §8.1).
//!
//! In Python these live under `workflow/` (`components/base.py:ComponentAbility`,
//! `workflow_config.py:{CompIOConfig, ExceptionConfig, NodeSpec}`) and
//! `graph/vertex.py` imports them **backwards** across the package boundary.
//! The Rust arch gate (`tests/arch_graph_independence.rs`) forbids that edge,
//! so the execution-consumed subset lives here in `graph` (the placement the
//! design doc prescribes for `ComponentAbility`/`CompIOConfig`); the workflow
//! layer will re-export from here when phase 6 lands.
//!
//! # Placement note
//!
//! `NodeSpec`/`ExceptionConfig` are pulled forward from the phase-6 commit
//! (design §8.1 places them in `workflow/config.rs`): the vertex's `init`
//! reads `abilities`/`stream_io_configs`/`max_retries`/`timeout`/
//! `exception_config` from day one (C15/C16), and the struct is complete as
//! specified — nothing will move later, `workflow/config.rs` will only gain
//! `WorkflowSpec`/`WorkflowConfig` + re-exports.
//!
//! # Serialization shape
//!
//! Python `NodeSpec.model_dump(mode="json")` serializes each ability as the
//! enum's tuple value (`["invoke", "batch in, batch out"]`). Rust-written
//! configs use the bare lowercase name (`"invoke"`). [`ComponentAbility`]'s
//! deserializer accepts both; serialization emits the bare name (round-trips
//! inside Rust).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

// ---- ComponentAbility (workflow/components/base.py:9) ----

/// A component's I/O pattern (Python `ComponentAbility`, tuple-valued enum).
///
/// `.name()` is the lowercase wire name — it participates in CNF
/// stream-source keys (`"{producer_id}-{ability}"`, design §11.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ComponentAbility {
    /// Batch in, batch out (`"invoke"`).
    Invoke,
    /// Batch in, stream out (`"stream"`).
    Stream,
    /// Stream in, batch out (`"collect"`).
    Collect,
    /// Stream in, stream out (`"transform"`).
    Transform,
}

impl ComponentAbility {
    /// Python `ComponentAbility.name` (lowercase wire name).
    pub fn name(&self) -> &'static str {
        match self {
            ComponentAbility::Invoke => "invoke",
            ComponentAbility::Stream => "stream",
            ComponentAbility::Collect => "collect",
            ComponentAbility::Transform => "transform",
        }
    }

    /// Python `ComponentAbility.desc`.
    pub fn desc(&self) -> &'static str {
        match self {
            ComponentAbility::Invoke => "batch in, batch out",
            ComponentAbility::Stream => "batch in, stream out",
            ComponentAbility::Collect => "stream in, batch out",
            ComponentAbility::Transform => "stream in, stream out",
        }
    }

    /// The batch-in abilities (`call`'s filter, vertex.py:669-670).
    pub fn is_call_ability(&self) -> bool {
        matches!(self, ComponentAbility::Invoke | ComponentAbility::Stream)
    }

    /// The stream-in abilities (`_stream_abilities`' filter, vertex.py:801-802).
    pub fn is_stream_ability(&self) -> bool {
        matches!(self, ComponentAbility::Collect | ComponentAbility::Transform)
    }
}

impl std::fmt::Display for ComponentAbility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Accept the bare name (`"invoke"`, Rust-written configs) and the pydantic
/// tuple dump (`["invoke", "batch in, batch out"]`, Python `model_dump`).
impl<'de> Deserialize<'de> for ComponentAbility {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let v = Value::deserialize(deserializer)?;
        let name = match &v {
            Value::String(s) => Some(s.as_str()),
            Value::Array(items) => items.first().and_then(|i| i.as_str()),
            _ => None,
        };
        match name {
            Some("invoke") => Ok(ComponentAbility::Invoke),
            Some("stream") => Ok(ComponentAbility::Stream),
            Some("collect") => Ok(ComponentAbility::Collect),
            Some("transform") => Ok(ComponentAbility::Transform),
            _ => Err(serde::de::Error::custom(format!(
                "unknown component ability: {v}"
            ))),
        }
    }
}

// ---- CompIOConfig (workflow_config.py:12) ----

/// Input/Output configuration for a component (Python `CompIOConfig`).
///
/// `inputs_schema`/`outputs_schema` are either a projection dict or a
/// transformer. Python carries the transformer as a live object; through JSON
/// only the dict form is representable, so the transformer path is
/// `Value::Null`-checked by the consumer (see `vertex`'s `pre_invoke` note).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CompIOConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs_schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs_schema: Option<Value>,
}

// ---- ExceptionConfig (workflow_config.py:22) ----

/// Per-node exception handling configuration (Python `ExceptionConfig`,
/// `extra: "allow"`). Only `handle_type` is recognized by the framework;
/// users may attach arbitrary extra fields for their
/// `component_error_recovery` handler.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExceptionConfig {
    #[serde(default = "default_handle_type")]
    pub handle_type: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_handle_type() -> String {
    "interrupt".to_string()
}

impl Default for ExceptionConfig {
    fn default() -> Self {
        Self {
            handle_type: default_handle_type(),
            extra: Map::new(),
        }
    }
}

// ---- NodeSpec (workflow_config.py:33) ----

/// Specification for a workflow node/component (Python `NodeSpec`).
///
/// `max_retries`/`timeout`/`exception_config` are the vertex retry/timeout
/// surface (**dropped by the Java port**, restored here per Python v0.1.19).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct NodeSpec {
    /// Configuration for regular (non-streaming) I/O.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_configs: Option<CompIOConfig>,
    /// Configuration for streaming I/O.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_io_configs: Option<CompIOConfig>,
    /// List of component abilities supported.
    #[serde(default)]
    pub abilities: Vec<ComponentAbility>,
    /// Retry budget. Python `ge=0`; negative means "execute once, no retry"
    /// (the vertex retry loop's `< 0` branch).
    #[serde(default)]
    pub max_retries: i32,
    /// Per-node execution timeout in seconds; `<= 0` means no timeout.
    #[serde(default = "default_timeout")]
    pub timeout: f64,
    /// Exception handling configuration for error recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception_config: Option<ExceptionConfig>,
    /// Human-readable component name; `None` falls back to comp_id at trace
    /// time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

fn default_timeout() -> f64 {
    -1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ability_names_are_lowercase_wire_names() {
        // Python ComponentAbility.name participates in CNF keys — lowercase.
        assert_eq!(ComponentAbility::Invoke.name(), "invoke");
        assert_eq!(ComponentAbility::Stream.name(), "stream");
        assert_eq!(ComponentAbility::Collect.name(), "collect");
        assert_eq!(ComponentAbility::Transform.name(), "transform");
        assert_eq!(ComponentAbility::Invoke.to_string(), "invoke");
        assert_eq!(ComponentAbility::Stream.desc(), "batch in, stream out");
    }

    #[test]
    fn ability_filters_match_vertex_call_sites() {
        // vertex.py:669 (call) and vertex.py:801 (_stream_abilities).
        for a in [
            ComponentAbility::Invoke,
            ComponentAbility::Stream,
            ComponentAbility::Collect,
            ComponentAbility::Transform,
        ] {
            assert_eq!(a.is_call_ability(), matches!(a.name(), "invoke" | "stream"));
            assert_eq!(
                a.is_stream_ability(),
                matches!(a.name(), "collect" | "transform")
            );
        }
    }

    #[test]
    fn ability_serde_bare_name_roundtrip() {
        let a = ComponentAbility::Invoke;
        let s = serde_json::to_string(&a).expect("ser");
        assert_eq!(s, "\"invoke\"");
        let back: ComponentAbility = serde_json::from_str(&s).expect("de");
        assert_eq!(back, a);
    }

    #[test]
    fn ability_deserializes_pyantic_tuple_dump() {
        // Python NodeSpec.model_dump(mode="json") emits the tuple value.
        let v: ComponentAbility =
            serde_json::from_str(r#"["invoke", "batch in, batch out"]"#).expect("de");
        assert_eq!(v, ComponentAbility::Invoke);
    }

    #[test]
    fn ability_unknown_name_is_rejected() {
        assert!(serde_json::from_str::<ComponentAbility>("\"batch\"").is_err());
        assert!(serde_json::from_str::<ComponentAbility>("42").is_err());
    }

    #[test]
    fn node_spec_parses_python_dump_shape() {
        // Exact field shape of a Python WorkflowSpec comp_configs entry.
        let raw = json!({
            "io_configs": {"inputs_schema": {"a": "${c1.out}"}, "outputs_schema": null},
            "stream_io_configs": null,
            "abilities": [["invoke", "batch in, batch out"], ["collect", "stream in, batch out"]],
            "max_retries": 2,
            "timeout": 1.5,
            "exception_config": {"handle_type": "interrupt", "user_field": 1},
            "name": null
        });
        let spec: NodeSpec = serde_json::from_value(raw).expect("parse");
        assert_eq!(
            spec.abilities,
            vec![ComponentAbility::Invoke, ComponentAbility::Collect]
        );
        assert_eq!(spec.max_retries, 2);
        assert_eq!(spec.timeout, 1.5);
        assert_eq!(
            spec.io_configs.as_ref().unwrap().inputs_schema,
            Some(json!({"a": "${c1.out}"}))
        );
        let ec = spec.exception_config.as_ref().unwrap();
        assert_eq!(ec.handle_type, "interrupt");
        assert_eq!(ec.extra.get("user_field"), Some(&json!(1)));
    }

    #[test]
    fn node_spec_defaults_match_python_field_defaults() {
        let spec: NodeSpec = serde_json::from_value(json!({})).expect("parse");
        assert_eq!(spec.abilities, Vec::new());
        assert_eq!(spec.max_retries, 0);
        assert_eq!(spec.timeout, -1.0);
        assert!(spec.io_configs.is_none());
        assert!(spec.exception_config.is_none());
        assert!(spec.name.is_none());
    }

    #[test]
    fn node_spec_bare_abilities_roundtrip() {
        let spec = NodeSpec {
            abilities: vec![ComponentAbility::Stream],
            max_retries: 3,
            ..NodeSpec::default()
        };
        let s = serde_json::to_string(&spec).expect("ser");
        assert!(s.contains("\"stream\""), "{s}");
        let back: NodeSpec = serde_json::from_str(&s).expect("de");
        assert_eq!(back, spec);
    }
}
