//! Single-agent schema: agent card, result, artifact, part.
//!
//! Mirrors Java `com.openjiuwen.core.singleagent.schema`:
//! - `AgentCard extends BaseCard` (adds `inputParams`/`outputParams` +
//!   `resolveParams`/`getInputParamsAsMap`/`getOutputParamsAsMap`/`toolInfo`)
//! - `AgentResult` (taskId/sessionId/status/artifacts/metadata)
//! - `Artifact` (artifactId/name/description/parts/metadata)
//! - `Part` mirrors `com.openjiuwen.core.common.schema.Part`
//!   (type/content/metadata). Kept local to `single_agent` (Rust
//!   `common::schema` has no `Part`) — documented divergence.
//!
//! # Divergence from Java
//! - `inputParams`/`outputParams` are `Object` (Map<String,Object> or
//!   `Class<?>`) in java; Rust has no `Class<?>` type token, so
//!   `resolve_params` maps `Some(Object)`→clone, anything else→empty. The
//!   java `Class<?>` branch (returns `{$javaClass: cls.getName()}`) has no
//!   Rust producer and is documented as a parity no-op.
//! - `AgentResult.status` uses `crate::controller::task::TaskStatus`
//!   (kebab-case serde matches java `getValue()`).
//! - No lombok `@Builder`; construction uses `new()` / `with_*` / struct
//!   literals, mirroring the rest of `single_agent`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::schema::BaseCard;
use crate::controller::task::TaskStatus;
use crate::foundation::tool::tool_info::ToolInfo;

/// Agent card — identity/metadata for an agent.
///
/// Java `com.openjiuwen.core.singleagent.schema.AgentCard extends BaseCard`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentCard {
    #[serde(flatten)]
    pub base: BaseCard,
    /// Input parameter schema (java `Object`: Map or Class<?>).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_params: Option<Value>,
    /// Output parameter schema (java `Object`: Map or Class<?>).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_params: Option<Value>,
}

impl AgentCard {
    /// 3-arg ctor (java `Builder.id/name/description`). Kept for call-site
    /// compatibility across `controller`, `runner`, `jni`, `py`.
    pub fn new(id: &str, name: &str, description: &str) -> Self {
        Self {
            base: BaseCard::with_id(id, name, description),
            input_params: None,
            output_params: None,
        }
    }

    pub fn id(&self) -> &str {
        &self.base.id
    }
    pub fn name(&self) -> &str {
        &self.base.name
    }
    pub fn description(&self) -> &str {
        &self.base.description
    }

    pub fn input_params(&self) -> Option<&Value> {
        self.input_params.as_ref()
    }
    pub fn output_params(&self) -> Option<&Value> {
        self.output_params.as_ref()
    }
    pub fn set_input_params(&mut self, params: Option<Value>) {
        self.input_params = params;
    }
    pub fn set_output_params(&mut self, params: Option<Value>) {
        self.output_params = params;
    }

    /// Resolve the given parameter holder to a JSON object map suitable for
    /// tool-info / JSON-schema contexts. Mirrors java `resolveParams(Object)`.
    ///
    /// Rust has no `Class<?>` type token, so the java `Class<?>` branch
    /// (which returns `{$javaClass: cls.getName()}`) has no Rust producer:
    /// `Some(Object)` → clone, anything else → empty object.
    fn resolve_params(params: Option<&Value>) -> Value {
        match params {
            Some(Value::Object(map)) => Value::Object(map.clone()),
            _ => Value::Object(serde_json::Map::new()),
        }
    }

    /// Get input params as a JSON object map (java `getInputParamsAsMap`).
    pub fn get_input_params_as_map(&self) -> Value {
        Self::resolve_params(self.input_params.as_ref())
    }

    /// Get output params as a JSON object map (java `getOutputParamsAsMap`).
    pub fn get_output_params_as_map(&self) -> Value {
        Self::resolve_params(self.output_params.as_ref())
    }

    /// Build a `ToolInfo` describing this agent as a callable tool.
    /// Mirrors java `toolInfo()` (`ToolInfo.builder().name().description()
    /// .parameters(getInputParamsAsMap()).build()`).
    pub fn tool_info(&self) -> ToolInfo {
        ToolInfo::new(
            self.name(),
            self.description(),
            self.get_input_params_as_map(),
        )
    }
}

/// Agent result data model.
///
/// Java `com.openjiuwen.core.singleagent.schema.AgentResult`. Carries the
/// task/session ids, lifecycle status, produced artifacts, and metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct AgentResult {
    pub task_id: Option<String>,
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
    #[serde(default)]
    pub metadata: serde_json::Map<String, Value>,
}

impl AgentResult {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_task(task_id: impl Into<String>) -> Self {
        Self {
            task_id: Some(task_id.into()),
            ..Default::default()
        }
    }
}

/// Artifact data model — a result artifact within an `AgentResult`.
///
/// Java `com.openjiuwen.core.singleagent.schema.Artifact`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Artifact {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub metadata: serde_json::Map<String, Value>,
}

impl Artifact {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }
}

/// Part data model — a content part within an `Artifact`.
///
/// Mirrors Java `com.openjiuwen.core.common.schema.Part` (type/content/
/// metadata). Kept local to `single_agent` because Rust's
/// `common::schema` does not define a `Part`; the single_agent module is
/// the sole consumer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Part {
    #[serde(default, rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub metadata: serde_json::Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn agent_card_new_sets_base_fields() {
        let card = AgentCard::new("id1", "Echo", "echo agent");
        assert_eq!(card.id(), "id1");
        assert_eq!(card.name(), "Echo");
        assert_eq!(card.description(), "echo agent");
        assert!(card.input_params.is_none());
        assert!(card.output_params.is_none());
    }

    #[test]
    fn agent_card_params_setters_and_getters() {
        let mut card = AgentCard::new("id1", "Echo", "d");
        card.set_input_params(Some(json!({"a": 1})));
        card.set_output_params(Some(json!({"b": 2})));
        assert_eq!(card.input_params(), Some(&json!({"a": 1})));
        assert_eq!(card.output_params(), Some(&json!({"b": 2})));
    }

    #[test]
    fn resolve_params_object_clones_map() {
        let mut card = AgentCard::new("id1", "Echo", "d");
        card.set_input_params(Some(json!({"a": 1})));
        assert_eq!(card.get_input_params_as_map(), json!({"a": 1}));
        assert_eq!(card.get_output_params_as_map(), json!({})); // None → empty
    }

    #[test]
    fn resolve_params_non_object_returns_empty() {
        // java Class<?> branch + scalar + None all yield empty in Rust
        // (no Class<?> producer on the Rust side; documented no-op).
        let mut card = AgentCard::new("id1", "Echo", "d");
        card.set_input_params(Some(json!("a-string")));
        assert_eq!(card.get_input_params_as_map(), json!({}));
        card.set_input_params(Some(json!([1, 2, 3])));
        assert_eq!(card.get_input_params_as_map(), json!({}));
    }

    #[test]
    fn tool_info_built_from_card() {
        let mut card = AgentCard::new("id1", "Echo", "echo agent");
        card.set_input_params(Some(json!({"q": "string"})));
        let info = card.tool_info();
        assert_eq!(info.name, "Echo");
        assert_eq!(info.description, "echo agent");
        assert_eq!(info.parameters, json!({"q": "string"}));
        assert_eq!(info.type_, "function");
    }

    #[test]
    fn agent_card_serde_roundtrip_with_params() {
        let mut card = AgentCard::new("id1", "Echo", "d");
        card.set_input_params(Some(json!({"a": 1})));
        card.set_output_params(Some(json!({"b": 2})));
        let s = serde_json::to_string(&card).unwrap();
        let back: AgentCard = serde_json::from_str(&s).unwrap();
        assert_eq!(card, back);
        // base fields flattened to top level (no "base" object)
        assert!(s.contains("\"id\""));
        assert!(s.contains("\"name\""));
        assert!(!s.contains("\"base\""));
    }

    #[test]
    fn agent_card_serde_omits_none_params() {
        let card = AgentCard::new("id1", "Echo", "d");
        let s = serde_json::to_string(&card).unwrap();
        assert!(!s.contains("inputParams"), "{s}");
        assert!(!s.contains("outputParams"), "{s}");
    }

    #[test]
    fn agent_result_defaults() {
        let r = AgentResult::new();
        assert!(r.task_id.is_none());
        assert!(r.session_id.is_none());
        assert!(r.status.is_none());
        assert!(r.artifacts.is_empty());
        assert!(r.metadata.is_empty());
    }

    #[test]
    fn agent_result_serde_roundtrip() {
        let r = AgentResult {
            task_id: Some("t1".into()),
            session_id: Some("s1".into()),
            status: Some(TaskStatus::Completed),
            artifacts: vec![Artifact::new("art1")],
            metadata: serde_json::Map::from_iter([("k".into(), json!("v"))]),
        };
        let s = serde_json::to_string(&r).unwrap();
        let back: AgentResult = serde_json::from_str(&s).unwrap();
        assert_eq!(r, back);
        // status serialized as kebab-case value (matches java getValue())
        assert!(s.contains("\"completed\""));
    }

    #[test]
    fn artifact_defaults_and_serde() {
        let a = Artifact::new("hello");
        assert_eq!(a.name, "hello");
        assert!(a.artifact_id.is_none());
        assert!(a.parts.is_empty());
        assert!(a.metadata.is_empty());
        let s = serde_json::to_string(&a).unwrap();
        let back: Artifact = serde_json::from_str(&s).unwrap();
        assert_eq!(a, back);
    }

    #[test]
    fn part_mirrors_common_schema_shape() {
        let p = Part {
            type_: "text".into(),
            content: "hello".into(),
            metadata: serde_json::Map::from_iter([("k".into(), json!("v"))]),
        };
        let s = serde_json::to_string(&p).unwrap();
        // type_ serializes as "type" (java field name)
        assert!(s.contains("\"type\":\"text\""), "{s}");
        assert!(s.contains("\"content\":\"hello\""));
        assert!(s.contains("\"metadata\""));
        let back: Part = serde_json::from_str(&s).unwrap();
        assert_eq!(p, back);
    }
}
