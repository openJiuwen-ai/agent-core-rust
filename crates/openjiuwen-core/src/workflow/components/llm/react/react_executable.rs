//! `react/react_executable.py` — `ReActAgentCompExecutable`.
//!
//! A thin facade: the node builds a `ReActAgent`, hands it the workflow
//! config, and delegates both abilities to it.
//!
//! # Python → Rust mapping (react_executable.py)
//!
//! | Python | here |
//! |---|---|
//! | `ReActAgentCompExecutable` (13) | [`ReActAgentCompExecutable`] |
//! | `__init__` (14-28) | [`ReActAgentCompExecutable::new`] + `build_react_agent` |
//! | `config` attribute (16) | [`ReActAgentCompExecutable::config`] |
//! | lazy `from …react_agent import ReActAgent` (17-19) | plain `use` (see divergences) |
//! | `_react_agent` (21-28) | `agent: Mutex<Option<ReActAgent>>` (see divergences) |
//! | the card literals (22-26) | [`REACT_AGENT_EXECUTABLE_ID`] / `_NAME` / `_DESCRIPTION` |
//! | `ability_manager` property (30-39) | [`ReActAgentCompExecutable::with_ability_manager`] |
//! | `invoke` (41-52) | [`ReActAgentCompExecutable::invoke_impl`] |
//! | `stream` (54-90) | [`ReActAgentCompExecutable::stream_impl`] |
//! | the `OutputSchema` → payload rewrite (78-83) | `react_stream_chunk` |
//! | the error dicts (49-52, 87-90) | `react_invoke_error` (stream: see divergences) |
//!
//! # Divergences (documented)
//!
//! 1. **Lazy import dropped.** Upstream imports `ReActAgent` *inside* `__init__`
//!    to break the `react_agent.py → base.py → ability_manager.py →
//!    workflow/__init__.py → react_executable.py` cycle. Rust's `single_agent`
//!    never names `crate::workflow` (its workflow-ability branch is deferred to
//!    `Runner::run_agent` by id), so the edge here is one-way and the `use` is
//!    plain. The edge itself is the 2026-10-03 拍板'd exemption recorded in
//!    `jiuwen-core-openjiuwen-core-structure-rules.md` §3/§4 (components only).
//! 2. **`Mutex<Option<ReActAgent>>` checkout.** Python keeps the agent in a
//!    plain field and reuses it across calls. Rust's [`BaseAgent::stream`]
//!    takes `self: Box<Self>` (the port's streaming shape), so the agent must
//!    be *owned* to stream; the field is therefore a slot the abilities
//!    **check out** for the duration of a call and **check back in** —
//!    `invoke` returns it, `stream` consumes it. A call that finds the slot
//!    empty (only possible right after a `stream`) rebuilds it from the config.
//!    This is the same idiom as `Runner::run_agent_streaming`, which takes the
//!    agent out of the resource manager.
//! 3. **`ability_manager` becomes a callback accessor.** Python returns the
//!    live `AbilityManager`; Rust cannot hand out a reference from behind the
//!    `Mutex` that guards the agent, so the property is
//!    [`ReActAgentCompExecutable::with_ability_manager`] — upstream's
//!    `executable.ability_manager.add(card)` reads
//!    `executable.with_ability_manager(|m| m.add(card))`.
//! 4. **The workflow node session is not reused as the agent session.** Python
//!    passes its `node.Session` straight into `ReActAgent.invoke`/`stream`
//!    (duck-typed). Rust's [`BaseAgent`] methods take the agent
//!    [`Session`](crate::session::session::Session) type, so both abilities
//!    build one with [`create_agent_session`] keyed by the node session's id
//!    (and the agent id) — the stream path is upstream's own shape
//!    (react_executable.py:63-66); `invoke` inherits it instead of sharing the
//!    node session's object.
//! 5. **`except Exception` on the stream has no reachable analogue.** Rust's
//!    `BaseAgent::stream` is infallible (the ReAct loop's errors are logged
//!    inside the spawned task, exactly as `ReActAgent::stream` swallows them),
//!    and `create_agent_session` cannot fail, so upstream's error chunk
//!    (87-90) is unreachable; the `invoke` error dict (49-52) *is* reachable and
//!    is kept. `str(exc)` is read as `BaseError::message()`.
//! 6. **`"content" in chunk.payload`** (80) requires `payload` to be a dict
//!    upstream (a non-dict raises `TypeError`). Rust reads the key with
//!    `Value::get`, so a non-object payload falls to the `else` branch instead
//!    of raising.

use std::sync::Mutex;

use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{json, Value};

use crate::common::exception::BaseError;
use crate::graph::executable::GraphStream;
use crate::session::node_session_api::NodeSessionApi;
use crate::session::session::create_agent_session;
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::BaseAbilityManager;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::react_agent::ReActAgent;
use crate::workflow::components::component::ComponentExecutable;

use super::react_config::ReActAgentCompConfig;

/// Python `AgentCard(id="react_agent_workflow_executable", …)`
/// (react_executable.py:23).
pub const REACT_AGENT_EXECUTABLE_ID: &str = "react_agent_workflow_executable";

/// Python `AgentCard(name="ReAct Agent Workflow Executable", …)`
/// (react_executable.py:24).
pub const REACT_AGENT_EXECUTABLE_NAME: &str = "ReAct Agent Workflow Executable";

/// Python `AgentCard(description="ReAct agent for workflow execution")`
/// (react_executable.py:25).
pub const REACT_AGENT_EXECUTABLE_DESCRIPTION: &str = "ReAct agent for workflow execution";

/// Build the workflow-specific card (react_executable.py:22-26).
fn workflow_executable_card() -> AgentCard {
    AgentCard::new(
        REACT_AGENT_EXECUTABLE_ID,
        REACT_AGENT_EXECUTABLE_NAME,
        REACT_AGENT_EXECUTABLE_DESCRIPTION,
    )
}

/// Python `ReActAgentCompExecutable` (react_executable.py:13) — the ReAct loop
/// as a workflow node.
pub struct ReActAgentCompExecutable {
    /// Python `self.config` (react_executable.py:16). Kept (not just moved
    /// into the agent) because divergence 2 needs it to rebuild an agent.
    config: ReActAgentCompConfig,
    /// Python `self._react_agent` (react_executable.py:21) — the checkout slot
    /// of divergence 2.
    agent: Mutex<Option<ReActAgent>>,
}

impl ReActAgentCompExecutable {
    /// Python `__init__` (react_executable.py:14-28): build the card-weighted
    /// agent and configure it. Infallible — `ReActAgent::configure` is, so
    /// upstream's constructor cannot fail either.
    pub fn new(config: ReActAgentCompConfig) -> Self {
        let agent = build_react_agent(&config);
        Self {
            config,
            agent: Mutex::new(Some(agent)),
        }
    }

    /// Python's `config` attribute (react_executable.py:16).
    pub fn config(&self) -> &ReActAgentCompConfig {
        &self.config
    }

    /// Python's `ability_manager` property (react_executable.py:30-39) — the
    /// public interface for adding tools/workflows/agents. Callback-shaped
    /// (divergence 3).
    pub fn with_ability_manager<R>(&self, f: impl FnOnce(&mut BaseAbilityManager) -> R) -> R {
        self.with_agent_mut(|agent| f(agent.ability_manager_mut()))
    }

    /// Run `f` against the slot's agent, rebuilding it from the config when the
    /// slot is empty (divergence 2). The rebuilt agent is kept for the next
    /// call, so a rebuild does not repeat.
    fn with_agent_mut<R>(&self, f: impl FnOnce(&mut ReActAgent) -> R) -> R {
        let mut guard = self
            .agent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(agent) = guard.as_mut() {
            return f(agent);
        }
        let mut fresh = build_react_agent(&self.config);
        let out = f(&mut fresh);
        *guard = Some(fresh);
        out
    }

    /// Take the slot's agent out (rebuilding it when empty). The guard is
    /// released before returning, so the caller may hold the agent across an
    /// `await` — a `MutexGuard` is not `Send`, which is why `invoke` cannot
    /// simply borrow through the lock.
    fn checkout_agent(&self) -> ReActAgent {
        let mut guard = self
            .agent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.take() {
            Some(agent) => agent,
            None => build_react_agent(&self.config),
        }
    }

    /// Put a checked-out agent back. A concurrent call that found the slot
    /// empty will have built its own agent; the last one back wins (the slot
    /// holds at most one, as Python's single `_react_agent` field does).
    fn checkin_agent(&self, agent: ReActAgent) {
        let mut guard = self
            .agent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(agent);
    }

    /// Python `invoke` (react_executable.py:41-52) — batch in, batch out.
    async fn invoke_impl(
        &self,
        inputs: Value,
        session: NodeSessionApi,
    ) -> Result<Value, BaseError> {
        let mut agent = self.checkout_agent();
        let agent_session = agent_session_for(&agent, &session);
        let result = agent.invoke(inputs, Some(agent_session)).await;
        self.checkin_agent(agent);
        // Python's `except Exception` (47-52) returns the error *as output*.
        match result {
            Ok(output) => Ok(output),
            Err(error) => Ok(react_invoke_error(&error)),
        }
    }

    /// Python `stream` (react_executable.py:54-90) — batch in, stream out.
    ///
    /// Upstream's `try` has no reachable Rust analogue (divergence 5): every
    /// step here is infallible, and `BaseAgent::stream` hands back the chunk
    /// stream directly.
    async fn stream_impl(
        &self,
        inputs: Value,
        session: NodeSessionApi,
    ) -> Result<GraphStream<Value>, BaseError> {
        let agent = self.checkout_agent();
        let agent_session = agent_session_for(&agent, &session);
        // Divergence 2: `stream` consumes the agent, which is why the slot is
        // left empty for the next call.
        let chunks = Box::new(agent).stream(inputs, Some(agent_session));
        Ok(Box::pin(chunks.map(|chunk| Ok(react_stream_chunk(chunk)))))
    }
}

/// Python `ReActAgent(card=…).configure(config)` (react_executable.py:21-28).
///
/// `configure` is Java's `void`-shaped mutator returning `&mut Self`; the
/// return value is discarded, as upstream discards `None`.
fn build_react_agent(config: &ReActAgentCompConfig) -> ReActAgent {
    let mut agent = ReActAgent::new(workflow_executable_card());
    agent.configure(config.0.clone());
    agent
}

/// Python's agent-session construction (react_executable.py:63-66):
/// `create_agent_session(session_id=session.get_session_id(), card=…)`.
///
/// Rust's [`create_agent_session`] takes an agent **id** instead of the card
/// (divergence 4).
fn agent_session_for(
    agent: &ReActAgent,
    session: &NodeSessionApi,
) -> crate::session::session::Session {
    create_agent_session(Some(session.session_id()), Some(agent.card().id()))
}

/// Python's error dict (react_executable.py:49-52):
/// `{"output": f"Error in ReAct execution: {str(e)}", "result_type": "error"}`.
fn react_invoke_error(error: &BaseError) -> Value {
    json!({
        "output": format!("Error in ReAct execution: {}", error.message()),
        "result_type": "error",
    })
}

/// Python's per-chunk rewrite (react_executable.py:78-83):
/// an `OutputSchema` of type `llm_output` carrying `content` collapses to
/// `{"output": content}`, any other chunk yields its `payload` as-is.
fn react_stream_chunk(chunk: OutputSchema) -> Value {
    if chunk.type_ == "llm_output" {
        if let Some(content) = chunk.payload.get("content") {
            return json!({ "output": content.clone() });
        }
    }
    chunk.payload
}

#[async_trait]
impl ComponentExecutable for ReActAgentCompExecutable {
    /// Python `invoke` (react_executable.py:41-52).
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(inputs, session).await
    }

    /// Python `stream` (react_executable.py:54-90).
    async fn stream(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        self.stream_impl(inputs, session).await
    }

    /// Python's base `component_type` (executable.py:59) resolves to `""`;
    /// this port's convention is the component class name (the sibling
    /// `LLMComponent` / `IntentDetectionComponent` impls do the same).
    fn component_type(&self) -> &str {
        "ReActAgentComp"
    }

    /// Python `type(executable).__name__` (vertex.py:88).
    fn class_name(&self) -> &str {
        "ReActAgentCompExecutable"
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures::StreamExt;
    use serde_json::json;

    use crate::common::exception::{build_error, StatusCode};
    use crate::session::internal::NodeSession;
    use crate::single_agent::ability::AbilityManager;
    use crate::tools::tool_card::ToolCard;
    use crate::workflow::components::condition::testing::mock_session;

    use super::*;

    /// The `mock_session` node (`test_react_agent_workflow.py` builds its
    /// node session the same way — `Session(NodeSession(...))`).
    fn node() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(NodeSession::new(session, "test-id", None, false), false)
    }

    fn config() -> ReActAgentCompConfig {
        ReActAgentCompConfig::default()
    }

    /// `test_component_creation`'s subject: the workflow card
    /// (react_executable.py:22-26).
    #[test]
    fn workflow_card_uses_the_upstream_literals() {
        let card = workflow_executable_card();
        assert_eq!(card.id(), "react_agent_workflow_executable");
        assert_eq!(card.name(), "ReAct Agent Workflow Executable");
        assert_eq!(card.description(), "ReAct agent for workflow execution");
    }

    /// `__init__` (react_executable.py:14-28): the agent exists and carries the
    /// card, before any call.
    #[test]
    fn new_builds_the_card_weighted_agent() {
        let executable = ReActAgentCompExecutable::new(config());
        let card = executable.with_agent_mut(|agent| agent.card().clone());
        assert_eq!(card.id(), REACT_AGENT_EXECUTABLE_ID);
        // The slot is the configured agent, and the config is kept for the
        // rebuild path (divergence 2).
        assert!(executable.agent.lock().unwrap().is_some());
    }

    /// The `ability_manager` property (react_executable.py:30-39) reached
    /// through the callback accessor (divergence 3): a tool added there is on
    /// the agent's manager.
    #[test]
    fn ability_manager_accessor_adds_to_the_agent_manager() {
        let executable = ReActAgentCompExecutable::new(config());
        let card = ToolCard::new("add", "add", "加法运算，计算两个数的和");
        let result = executable.with_ability_manager(|mgr| mgr.add(card));
        assert!(result.added, "reason: {}", result.reason);
        let names: Vec<String> = executable
            .with_ability_manager(|mgr| mgr.list_tool_info())
            .into_iter()
            .map(|info| info.name)
            .collect();
        assert_eq!(names, vec!["add".to_string()]);
    }

    /// Divergence 2: the slot holds at most one agent. Checking it out empties
    /// it, and the next access rebuilds from the config — so abilities added
    /// through the accessor do not survive a checked-out (streaming) call.
    #[test]
    fn a_checked_out_agent_is_rebuilt_without_the_registered_abilities() {
        let executable = ReActAgentCompExecutable::new(config());
        let card = ToolCard::new("add", "add", "加法运算");
        assert!(executable.with_ability_manager(|mgr| mgr.add(card)).added);

        let taken = executable.checkout_agent();
        assert!(executable.agent.lock().unwrap().is_none());
        drop(taken);

        let names: Vec<String> = executable
            .with_ability_manager(|mgr| mgr.list_tool_info())
            .into_iter()
            .map(|info| info.name)
            .collect();
        assert!(
            names.is_empty(),
            "the rebuilt agent starts from the config alone: {names:?}"
        );
    }

    /// react_executable.py:49-52 — the `invoke` error dict.
    #[test]
    fn invoke_error_is_returned_as_output() {
        let error = build_error(StatusCode::ModelServiceConfigError, "no model configured");
        assert_eq!(
            react_invoke_error(&error),
            json!({
                "output": "Error in ReAct execution: no model configured",
                "result_type": "error",
            })
        );
    }

    /// react_executable.py:78-83 — the per-chunk rewrite.
    #[test]
    fn stream_chunk_rewrite_table() {
        // llm_output carrying `content` collapses to `{"output": content}` (the
        // other payload keys are dropped).
        assert_eq!(
            react_stream_chunk(OutputSchema::new(
                "llm_output",
                0,
                json!({"content": "北京", "result_type": "answer"}),
            )),
            json!({"output": "北京"})
        );
        // llm_output without `content` yields the payload as-is.
        assert_eq!(
            react_stream_chunk(OutputSchema::new(
                "llm_output",
                1,
                json!({"result_type": "answer"})
            )),
            json!({"result_type": "answer"})
        );
        // Any other type yields the payload as-is (content or not).
        assert_eq!(
            react_stream_chunk(OutputSchema::new(
                "tool_call",
                2,
                json!({"content": "ignored"})
            )),
            json!({"content": "ignored"})
        );
        // Divergence 6: a non-object payload falls through instead of raising
        // the `TypeError` Python's `"content" in chunk.payload` would.
        assert_eq!(
            react_stream_chunk(OutputSchema::new("llm_output", 3, json!("bare"))),
            json!("bare")
        );
    }

    #[test]
    fn component_type_and_class_name_match_the_port_convention() {
        let executable = ReActAgentCompExecutable::new(config());
        assert_eq!(executable.component_type(), "ReActAgentComp");
        assert_eq!(executable.class_name(), "ReActAgentCompExecutable");
    }

    #[test]
    fn config_accessor_returns_the_wrapped_config() {
        let executable = ReActAgentCompExecutable::new(config());
        assert_eq!(executable.config().0.model_provider, "openai");
    }

    /// react_executable.py:54-90 — `stream` consumes the agent (divergence 2)
    /// and still hands back a live stream.
    ///
    /// The loop itself cannot run without a provider, and `BaseAgent::stream`
    /// logs that inside its worker task rather than surfacing it (divergence
    /// 5), so the stream is expected to end without frames — what this pins is
    /// the *slot* half: `stream` is only callable because the returned handle
    /// no longer borrows the agent.
    #[tokio::test]
    async fn stream_checks_the_agent_out_and_closes_without_a_provider() {
        let executable = ReActAgentCompExecutable::new(config());
        let card = ToolCard::new("add", "add", "加法运算");
        assert!(executable.with_ability_manager(|mgr| mgr.add(card)).added);

        let stream = executable
            .stream_impl(json!({"query": "用 add 计算 123 + 456"}), node())
            .await
            .expect("stream setup is infallible");
        assert!(
            executable.agent.lock().unwrap().is_none(),
            "the streaming call owns the agent for its duration"
        );

        let frames = tokio::time::timeout(Duration::from_secs(10), stream.collect::<Vec<_>>())
            .await
            .expect("the provider-less loop must end the channel, not hang");
        assert!(
            frames.is_empty(),
            "no provider is configured, so no frame is emitted: {frames:?}"
        );
    }
}
