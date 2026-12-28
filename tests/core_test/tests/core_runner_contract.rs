//! Migrated from Java `agent-core-contract/.../runner/RunnerContractTest.java`.
//!
//! Rust differences:
//! - There is no per-instance `RunnerImpl`; `Runner` is a global static facade
//!   over the process-wide `ResourceMgr` (`Runner::resource_mgr()`).
//! - `run_agent` / `run_agent_streaming` are async and return
//!   `Arc<dyn Result<Value>>` / `Stream<OutputSchema>`.
//! - Agents implement `BaseAgent`; `ResourceMgr::add_agent` stores a factory
//!   that builds a fresh agent instance on each resolution.

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::{stream::BoxStream, Stream, StreamExt};
use openjiuwen_core::agents::rail::AgentRail;
use openjiuwen_core::agents::{
    AgentCard, BaseAbilityManager, BaseAgent, SystemPromptBuilder,
};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::runner::{AgentRef, ResourceMgr, Runner};
use openjiuwen_core::session::{OutputSchema, Session};
use serde_json::{json, Value};

struct EchoAgent {
    card: AgentCard,
    ability: BaseAbilityManager,
    prompt: SystemPromptBuilder,
}

impl EchoAgent {
    fn new(id: &str) -> Self {
        Self {
            card: AgentCard::new(id, "echo-agent", "echo agent"),
            ability: BaseAbilityManager::new(),
            prompt: SystemPromptBuilder::new(),
        }
    }
}

#[async_trait]
impl BaseAgent for EchoAgent {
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
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        let session_id = session
            .as_ref()
            .map(|s| s.get_session_id().to_string())
            .unwrap_or_default();
        Ok(json!({"echo": inputs.get("value").cloned(), "session_id": session_id}))
    }

    fn stream(
        self: Box<Self>,
        inputs: Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        let session_id = session
            .as_ref()
            .map(|s| s.get_session_id().to_string())
            .unwrap_or_default();
        let value = inputs.get("value").cloned().unwrap_or(Value::Null);
        let item = OutputSchema::new(
            "answer",
            0,
            json!({"echo": value, "session_id": session_id}),
        );
        Box::pin(futures::stream::iter(vec![item]))
    }
}

fn echo_factory(id: &str) -> Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync> {
    let id = id.to_string();
    Arc::new(move || Box::new(EchoAgent::new(&id)) as Box<dyn BaseAgent>)
}

#[tokio::test]
async fn run_agent_by_id_invokes_managed_agent_and_returns_result() {
    {
        let mgr = Runner::resource_mgr();
        let mut guard = mgr.write().await;
        guard.add_agent(
            AgentCard::new("contract-echo-agent", "echo-agent", ""),
            echo_factory("contract-echo-agent"),
            "",
        );
    }

    let session = Session::with_agent(Some("contract-session"), "contract-echo-agent");
    let result = Runner::run_agent(
        AgentRef::Id("contract-echo-agent".to_string()),
        json!({"value": "hello"}),
        Some(session),
    )
    .await;

    assert!(result.is_ok());
    let value = result.get_value().expect("ok value");
    assert_eq!(value["echo"], "hello");
    assert_eq!(value["session_id"], "contract-session");

    Runner::release("contract-session").await;
    let mgr = Runner::resource_mgr();
    let mut guard = mgr.write().await;
    let _ = guard.remove_agent(
        "contract-echo-agent",
        &[],
        openjiuwen_core::common::TagMatchStrategy::All,
        true,
    );
}

#[tokio::test]
async fn run_agent_streaming_yields_agent_chunks() {
    let session = Session::with_agent(Some("contract-stream-session"), "echo-agent");
    let stream: BoxStream<'static, OutputSchema> = Runner::run_agent_streaming(
        AgentRef::Instance(Box::new(EchoAgent::new("echo-agent"))),
        json!({"value": "streamed"}),
        Some(session),
    )
    .await
    .expect("stream start");

    let items: Vec<OutputSchema> = stream.collect().await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].type_, "answer");
    assert_eq!(items[0].payload["echo"], "streamed");
    assert_eq!(items[0].payload["session_id"], "contract-stream-session");

    Runner::release("contract-stream-session").await;
}

#[tokio::test]
async fn resource_mgr_adds_and_builds_agent_factory() {
    let mut mgr = ResourceMgr::new();
    let card = AgentCard::new("resource-agent", "resource-agent", "");
    mgr.add_agent(card, echo_factory("resource-agent"), "");

    let built = mgr
        .get_agent_by_id("resource-agent")
        .expect("agent registered")
        .build();
    assert_eq!(built.card().id(), "resource-agent");
}

#[test]
fn generate_workflow_key_matches_id_and_version() {
    assert_eq!(Runner::generate_workflow_key("wf", Some("v2")), "wf_v2");
    assert_eq!(Runner::generate_workflow_key("wf", None), "wf_");
}
