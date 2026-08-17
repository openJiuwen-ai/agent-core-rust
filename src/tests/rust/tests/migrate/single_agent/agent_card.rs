//! 迁移自 Java `singleagent/schema/SchemaTest.java` 及 `DataClassCoverageTest.java`
//! 中关于 `AgentCard`/`AgentResult`/`Artifact`/`Part` 的用例。
//!
//! Java 的 `AgentCard.builder()` 会为未显式指定的 `id` 自动生成；Rust 的
//! `AgentCard::new(id, name, description)` 需显式传 id，因此默认 id 用例改为验证
//! 显式传入的 id 被保留。

use serde_json::json;

use openjiuwen_core::controller::task::TaskStatus;
use openjiuwen_core::single_agent::agent_card::{AgentCard, AgentResult, Artifact, Part};

// ==================== AgentCard ====================

#[test]
fn agent_card_new_sets_fields() {
    // Java `testAgentCardBuilder`。
    let mut card = AgentCard::new("id-1", "myAgent", "A test agent");
    card.set_input_params(Some(json!({"query": {"type": "string"}})));
    card.set_output_params(Some(json!({"result": {"type": "string"}})));
    assert_eq!(card.name(), "myAgent");
    assert_eq!(card.description(), "A test agent");
    assert!(card.get_input_params_as_map().get("query").is_some());
    assert!(card.get_output_params_as_map().get("result").is_some());
}

#[test]
fn agent_card_id_preserved() {
    // Java `testAgentCardDefaultId`（Rust 显式传 id）。
    let card = AgentCard::new("preserved-id", "", "");
    assert_eq!(card.id(), "preserved-id");
    assert!(!card.id().is_empty());
}

#[test]
fn agent_card_defaults_empty() {
    // Java `testAgentCardDefaults`。
    let card = AgentCard::new("id", "", "");
    assert_eq!(card.name(), "");
    assert_eq!(card.description(), "");
    assert!(card.input_params().is_none());
    assert!(card.output_params().is_none());
}

#[test]
fn agent_card_tool_info() {
    // Java `testAgentCardToolInfo`。
    let mut card = AgentCard::new("id", "agent1", "desc");
    card.set_input_params(Some(json!({"type": "object"})));
    let info = card.tool_info();
    assert_eq!(info.name, "agent1");
    assert_eq!(info.description, "desc");
    assert_eq!(info.parameters, json!({"type": "object"}));
}

#[test]
fn agent_card_tool_info_null_params_not_null() {
    // Java `testAgentCardToolInfoNullInputParams`。
    let card = AgentCard::new("id", "agent2", "no params");
    let info = card.tool_info();
    assert!(info.parameters.is_object());
}

#[test]
fn agent_card_params_as_map() {
    // Java `DataClassCoverageTest.testAgentCardGettersSetters`。
    let mut card = AgentCard::new("id", "agent", "desc");
    card.set_input_params(Some(json!({"q": {"type": "string"}})));
    card.set_output_params(Some(json!({"o": {"type": "string"}})));
    assert!(card.get_input_params_as_map().get("q").is_some());
    assert!(card.get_output_params_as_map().get("o").is_some());
}

#[test]
fn agent_card_serde_roundtrip() {
    // `DataClassCoverageTest` 的 equals/hashCode 语义在 Rust 由 `PartialEq` 覆盖。
    let mut a = AgentCard::new("id-1", "a", "d");
    a.set_input_params(Some(json!({"x": 1})));
    let s = serde_json::to_string(&a).unwrap();
    let b: AgentCard = serde_json::from_str(&s).unwrap();
    assert_eq!(a, b);
}

// ==================== AgentResult ====================

#[test]
fn agent_result_builder() {
    // Java `testAgentResultBuilder`。
    let result = AgentResult {
        task_id: Some("task-1".to_string()),
        session_id: Some("sess-1".to_string()),
        status: None,
        artifacts: Vec::new(),
        metadata: serde_json::Map::new(),
    };
    assert_eq!(result.task_id.as_deref(), Some("task-1"));
    assert_eq!(result.session_id.as_deref(), Some("sess-1"));
    assert!(result.artifacts.is_empty());
    assert!(result.metadata.is_empty());
}

#[test]
fn agent_result_with_artifacts() {
    // Java `testAgentResultWithArtifacts`。
    let artifact = Artifact {
        artifact_id: Some("art-1".to_string()),
        name: "myArtifact".to_string(),
        description: "test artifact".to_string(),
        parts: Vec::new(),
        metadata: serde_json::Map::new(),
    };
    let result = AgentResult {
        task_id: None,
        session_id: None,
        status: Some(TaskStatus::Completed),
        artifacts: vec![artifact],
        metadata: serde_json::Map::from_iter([("key".to_string(), json!("value"))]),
    };
    assert_eq!(result.artifacts.len(), 1);
    assert_eq!(result.artifacts[0].name, "myArtifact");
    assert_eq!(result.metadata.get("key"), Some(&json!("value")));
    assert_eq!(result.status, Some(TaskStatus::Completed));
}

#[test]
fn agent_result_serde_roundtrip() {
    let r = AgentResult {
        task_id: Some("t".to_string()),
        session_id: Some("s".to_string()),
        status: Some(TaskStatus::Failed),
        artifacts: vec![Artifact::new("art")],
        metadata: serde_json::Map::new(),
    };
    let s = serde_json::to_string(&r).unwrap();
    let back: AgentResult = serde_json::from_str(&s).unwrap();
    assert_eq!(r, back);
}

// ==================== Artifact ====================

#[test]
fn artifact_builder() {
    // Java `testArtifactBuilder`。
    let artifact = Artifact {
        artifact_id: Some("a1".to_string()),
        name: "file.txt".to_string(),
        description: "A file".to_string(),
        parts: Vec::new(),
        metadata: serde_json::Map::new(),
    };
    assert_eq!(artifact.artifact_id.as_deref(), Some("a1"));
    assert_eq!(artifact.name, "file.txt");
    assert_eq!(artifact.description, "A file");
    assert!(artifact.parts.is_empty());
    assert!(artifact.metadata.is_empty());
}

#[test]
fn artifact_defaults() {
    // Java `testArtifactDefaults`。
    let artifact = Artifact::new("name");
    assert!(artifact.artifact_id.is_none());
    assert!(artifact.parts.is_empty());
    assert!(artifact.metadata.is_empty());
}

#[test]
fn artifact_with_metadata() {
    // Java `testArtifactWithMetadata`。
    let artifact = Artifact {
        artifact_id: None,
        name: String::new(),
        description: String::new(),
        parts: Vec::new(),
        metadata: serde_json::Map::from_iter([("mime".to_string(), json!("text/plain"))]),
    };
    assert_eq!(artifact.metadata.get("mime"), Some(&json!("text/plain")));
}

#[test]
fn artifact_with_parts() {
    // Java `DataClassCoverageTest.testArtifactGettersSetters`。
    let part = Part {
        type_: "text".to_string(),
        content: "hello".to_string(),
        metadata: serde_json::Map::new(),
    };
    let a = Artifact {
        artifact_id: Some("aid-1".to_string()),
        name: "artifact".to_string(),
        description: "desc".to_string(),
        parts: vec![part],
        metadata: serde_json::Map::from_iter([("m".to_string(), json!("v"))]),
    };
    assert_eq!(a.parts.len(), 1);
    assert_eq!(a.parts[0].type_, "text");
    assert_eq!(a.parts[0].content, "hello");
    assert_eq!(a.metadata.get("m"), Some(&json!("v")));
}

#[test]
fn part_serde_uses_type_field_name() {
    // Java `Part.type` 序列化为 `type`（Rust `type_` 经 `rename = "type"`）。
    let p = Part {
        type_: "text".to_string(),
        content: "hello".to_string(),
        metadata: serde_json::Map::new(),
    };
    let s = serde_json::to_string(&p).unwrap();
    assert!(s.contains("\"type\":\"text\""), "{s}");
    let back: Part = serde_json::from_str(&s).unwrap();
    assert_eq!(p, back);
}