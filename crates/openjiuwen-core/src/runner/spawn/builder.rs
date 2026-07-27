//! SpawnAgentBuilder + SpawnAgentFactory - the rust-binary route's agent
//! constructor registry (B1).
//!
//! Mirrors the [`crate::session::checkpointer::CheckpointerFactory`] pattern:
//! a process-global `OnceLock<Mutex<HashMap<String, Arc<dyn SpawnAgentBuilder>>>>`
//! maps a builder name (the `agent_type` payload field) to a constructor that
//! builds a `Box<dyn BaseAgent>` from `init_kwargs`.
//!
//! This is B1 net-new infrastructure: the `openjiuwen-spawn` binary (see
//! `crates/openjiuwen-spawn`) registers builders here and, on receiving an
//! `INPUT` with `agent_kind = rust_agent`, calls
//! [`SpawnAgentFactory::create`] to build the agent. It replaces java
//! `ChildProcess`'s `Class.forName(FQN)` reflection with a programmatic
//! registry - rust has no equivalent of loading a class by java FQN.
//!
//! No current caller sends `agent_kind = rust_agent`, so this registry is
//! dormant until a rust-native consumer opts into subprocess isolation.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::single_agent::base::BaseAgent;

/// Builds a `Box<dyn BaseAgent>` from `init_kwargs` for the rust-binary spawn
/// route (the rust analogue of java `ChildProcess.instantiate(agentClass,
/// initKwargs)` - but keyed by a registered builder name, not a java FQN).
pub trait SpawnAgentBuilder: Send + Sync {
    /// Builder name - matches the `agent_type` payload field that selects it.
    fn name(&self) -> &str;
    /// Construct the agent from `init_kwargs` (java `init_kwargs` map).
    fn build(&self, init_kwargs: &Map<String, Value>) -> Result<Box<dyn BaseAgent>, BaseError>;
}

/// Registry/factory for [`SpawnAgentBuilder`]s (mirrors
/// `CheckpointerFactory`). Builders are registered programmatically (by the
/// `openjiuwen-spawn` binary's startup, or by tests); `create` looks one up by
/// name and builds the agent.
pub struct SpawnAgentFactory;

impl SpawnAgentFactory {
    fn registry() -> &'static Mutex<HashMap<String, Arc<dyn SpawnAgentBuilder>>> {
        static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<dyn SpawnAgentBuilder>>>> =
            OnceLock::new();
        REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
    }

    /// Register `builder` under `builder.name()` (overwrites - mirrors
    /// `CheckpointerFactory::register`).
    pub fn register(builder: Arc<dyn SpawnAgentBuilder>) {
        if let Ok(mut reg) = Self::registry().lock() {
            reg.insert(builder.name().to_string(), builder);
        }
    }

    /// Number of registered builders (test/diagnostic helper).
    pub fn count() -> usize {
        Self::registry().lock().map(|r| r.len()).unwrap_or(0)
    }

    /// Build an agent by `name` from `init_kwargs` (the rust-binary route's
    /// agent construction). Errors if no builder is registered for `name`.
    pub fn create(
        name: &str,
        init_kwargs: &Map<String, Value>,
    ) -> Result<Box<dyn BaseAgent>, BaseError> {
        let builder = {
            let reg = Self::registry()
                .lock()
                .map_err(|e| build_error(StatusCode::ConfigError, format!("registry lock: {e}")))?;
            reg.get(name)
                .cloned()
                .ok_or_else(|| {
                    build_error(
                        StatusCode::ConfigError,
                        format!("No spawn agent builder registered for agent_type: {name}"),
                    )
                })?
        };
        builder.build(init_kwargs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::spawn::message::SpawnAgentKind;
    use crate::single_agent::ability::AbilityManager;
    use crate::single_agent::card::AgentCard;
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;
    use async_trait::async_trait;
    use futures::Stream;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Minimal BaseAgent that counts how many times its builder was invoked -
    /// lets the registry test assert `create` actually built an instance.
    struct CountingAgent {
        card: AgentCard,
        ability: AbilityManager,
        prompt: SystemPromptBuilder,
    }
    impl CountingAgent {
        fn new() -> Self {
            Self {
                card: AgentCard::new("spawn-test", "Counting", "counting agent"),
                ability: AbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }
    #[async_trait]
    impl BaseAgent for CountingAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &AbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut AbilityManager {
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
            inputs: serde_json::Value,
            _session: Option<crate::session::session::Session>,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(inputs)
        }
        fn stream(
            self: Box<Self>,
            _inputs: serde_json::Value,
            _session: Option<crate::session::session::Session>,
        ) -> Pin<Box<dyn Stream<Item = crate::session::stream::OutputSchema> + Send>> {
            Box::pin(futures::stream::iter(vec![]))
        }
    }

    struct CountingBuilder {
        name: String,
        calls: Arc<AtomicUsize>,
    }
    impl SpawnAgentBuilder for CountingBuilder {
        fn name(&self) -> &str {
            &self.name
        }
        fn build(&self, _init_kwargs: &Map<String, Value>) -> Result<Box<dyn BaseAgent>, BaseError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(CountingAgent::new()))
        }
    }

    #[test]
    fn register_and_create_invokes_builder() {
        let calls = Arc::new(AtomicUsize::new(0));
        let builder = Arc::new(CountingBuilder {
            name: "spawn-test-counting".to_string(),
            calls: calls.clone(),
        });
        SpawnAgentFactory::register(builder);
        let init = Map::new();
        let agent = SpawnAgentFactory::create("spawn-test-counting", &init);
        assert!(agent.is_ok(), "create should succeed after register");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(agent.unwrap().card().id(), "spawn-test");
        let _ = SpawnAgentKind::RustAgent; // ensure B1 kind is in scope/usable
    }

    #[test]
    fn create_unknown_name_errors() {
        let err = SpawnAgentFactory::create("spawn-test-not-registered", &Map::new());
        // Use `.err().unwrap()` (not `unwrap_err()`): `unwrap_err` would require
        // `Box<dyn BaseAgent>: Debug`, which the trait object doesn't impl.
        assert!(err.is_err());
        assert_eq!(err.err().unwrap().status(), StatusCode::ConfigError);
    }
}
