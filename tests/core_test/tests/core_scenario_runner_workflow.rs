//! Migrated from Java
//! `agent-core-contract/.../scenario/RunnerAndWorkflowFunctionalTest.java`.
//!
//! Ported cases:
//! - ResourceMgr duplicate agent registration upsert + remove;
//! - Workflow without explicit card id keeps a non-null default id and rejects
//!   inputs that fail its JSON schema.
//!
//! Not ported:
//! - `runnerShouldInvokeAndStreamTypedAgentGroup`: Rust `Runner` has no public
//!   `RunnerImpl` group instance API equivalent in this facade (`TeamCard` /
//!   `TeamFactory` are not re-exported for black-box construction here).
//! - skip-inputs-validation re-run: Rust `Workflow::invoke` always validates
//!   (no public `skip_inputs_validate` flag; see workflow.rs divergences).

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::agents::rail::AgentRail;
use openjiuwen_core::agents::{AgentCard, BaseAbilityManager, BaseAgent, SystemPromptBuilder};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::common::TagMatchStrategy;
use openjiuwen_core::graph::EdgeSource;
use openjiuwen_core::runner::ResourceMgr;
use openjiuwen_core::session::{create_workflow_session, OutputSchema, Session};
use openjiuwen_core::workflow::{
    CallbackComponent, Start, Workflow, WorkflowCard, WorkflowNodeBody,
};
use serde_json::{json, Value};

struct MarkedAgent {
    card: AgentCard,
    ability: BaseAbilityManager,
    prompt: SystemPromptBuilder,
}

impl MarkedAgent {
    fn new(description: &str) -> Self {
        Self {
            card: AgentCard::new("fs20-agent", "fs20-agent", description),
            ability: BaseAbilityManager::new(),
            prompt: SystemPromptBuilder::new(),
        }
    }
}

#[async_trait]
impl BaseAgent for MarkedAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }
    fn ability_manager(&self) -> &BaseAbilityManager {
        &self.ability
    }
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        &mut self.ability
    }
    fn prompt_builder(&self) -> &SystemPromptBuilder {
        &self.prompt
    }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        &mut self.prompt
    }
    async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        Ok(())
    }
    async fn invoke(
        &mut self,
        _inputs: Value,
        _session: Option<Session>,
    ) -> Result<Value, BaseError> {
        Ok(Value::Null)
    }
    fn stream(
        self: Box<Self>,
        _inputs: Value,
        _session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        drop(self);
        Box::pin(futures::stream::empty())
    }
}

struct IdentityBody;

#[async_trait]
impl WorkflowNodeBody for IdentityBody {
    async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
        Ok(inputs)
    }
}

#[tokio::test]
async fn resource_mgr_duplicate_agent_should_upsert_and_remove() {
    let mut mgr = ResourceMgr::new();
    let card = AgentCard::new("fs20-agent", "fs20-agent", "");

    mgr.add_agent(
        card.clone(),
        Arc::new(|| Box::new(MarkedAgent::new("first")) as Box<dyn BaseAgent>),
        "",
    );
    let first = mgr
        .get_agent_by_id("fs20-agent")
        .expect("first agent registered")
        .build();
    assert_eq!(first.card().description(), "first");

    // Re-registering the same agentId should upsert (latest instance wins).
    mgr.add_agent(
        card,
        Arc::new(|| Box::new(MarkedAgent::new("second")) as Box<dyn BaseAgent>),
        "",
    );
    let second = mgr
        .get_agent_by_id("fs20-agent")
        .expect("second agent registered")
        .build();
    assert_eq!(second.card().description(), "second");

    let _ = mgr.remove_agent("fs20-agent", &[], TagMatchStrategy::All, true);
    assert!(mgr.get_agent_by_id("fs20-agent").is_none());
}

#[tokio::test]
async fn workflow_without_card_id_should_keep_default_id_and_validate_inputs() {
    let card = WorkflowCard {
        input_params: Some(json!({
            "type": "object",
            "properties": {"value": {"type": "integer"}},
            "required": ["value"]
        })),
        ..WorkflowCard::default()
    };
    assert!(
        !card.id.is_empty(),
        "WorkflowCard::default() should provide a non-empty default id"
    );

    let mut flow = Workflow::new(card);
    flow.set_start_comp(
        "start",
        &Start,
        Some(json!({"value": "${value}"})),
        None,
        None,
    )
    .expect("set start");
    let identity = CallbackComponent::new(Arc::new(IdentityBody));
    flow.set_end_comp(
        "end",
        &identity,
        Some(json!({"result": "${start.value}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "end")
        .expect("start->end");

    let error = flow
        .invoke(
            json!({"value": "bad"}),
            create_workflow_session(Some("runner-workflow-bad")),
            None,
        )
        .await
        .expect_err("bad input type must fail validation");
    assert!(
        error.message().to_lowercase().contains("integer")
            || error.message().to_lowercase().contains("type")
            || error.message().to_lowercase().contains("valid"),
        "unexpected validation error: {}",
        error.message()
    );

    let output = flow
        .invoke(
            json!({"value": 7}),
            create_workflow_session(Some("runner-workflow-ok")),
            None,
        )
        .await
        .expect("valid input succeeds");
    assert_eq!(output.result["result"], 7, "result={}", output.result);
}
