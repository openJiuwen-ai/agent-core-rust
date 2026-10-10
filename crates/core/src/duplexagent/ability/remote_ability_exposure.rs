//! Remote A2A ability exposure — 方案一线 C. No Java gold (the Java demo
//! registers remote agents through `ResourceMgr.addAgent` with hand-written
//! cards; here the metadata comes from the fetched Agent Card cached by
//! `remote_agent_access::attach`).
//!
//! [`expose_remote_ability`] converts the cached remote Agent Card into a core
//! `AgentCard` (`card_adapter::remote_card_to_agent_card`) and registers it on
//! the *local* agent's ability manager, so the LLM planner can see and select
//! the remote capability; [`remove_remote_ability`] pulls it back out.
//!
//! Local-agent access path: the duplex agent registry
//! (`agent_registry::get_duplex_react_agent`) →
//! `DuplexReActAgent::add_agent_shared` — the documented `&self` shared-inbox
//! seam (the `init()`-stashed `Weak` back-refs make `Arc::get_mut` /
//! `ability_manager_mut` unreachable after Arc-sharing). Only the duplex
//! registry is supported: on a plain `ReActAgent`/`ControllerAgent` the base
//! ability manager neither projects agent cards into `list_tool_info` nor
//! dispatches them, so exposing there would be a silent no-op — those ids get
//! an explicit NotFound-class error instead.
//!
//! Lifecycle linkage: the exposure map (`remote agent_id → local agent_id →
//! tool name`) is kept here, and driven from `remote_agent_access::attach` via
//! the [`RemoteAbilityLifecycle`] hook (dependency inversion — `attach` must
//! not name `duplexagent`): detach cascades removal, an in-place update
//! refreshes the exposed metadata with the new card.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Once, OnceLock};

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::agent_registry::get_duplex_react_agent;
use crate::remote_agent_access::remoteclient::attach::{
    attached_remote_card, set_remote_ability_lifecycle_hook, RemoteAbilityLifecycle,
};
use crate::remote_agent_access::remoteclient::card_adapter::remote_card_to_agent_card;
use crate::remote_agent_access::remoteclient::get_remote_agent;

/// Exposure map: remote agent_id → (local agent_id → exposed tool name). The
/// tool name is recorded because an update may change the card name — removal
/// must use the name that was actually exposed.
#[derive(Default)]
struct ExposureState {
    exposed: HashMap<String, HashMap<String, String>>,
}

fn exposures() -> &'static Mutex<ExposureState> {
    static STATE: OnceLock<Mutex<ExposureState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ExposureState::default()))
}

/// Expose an attached remote A2A agent's metadata on a local agent's ability
/// manager (`Ability::Agent` card). Idempotent: a repeated expose removes the
/// old card before adding the new one.
///
/// Errors: blank ids / remote not attached → NotFound-class; no cached card
/// (the remote was not attached via `attach_remote_a2a_agent`) →
/// [`StatusCode::SysOperationCardParamError`]; local agent not in the duplex
/// registry → NotFound-class (see the module doc for why only duplex is
/// supported).
pub async fn expose_remote_ability(
    local_agent_id: &str,
    remote_agent_id: &str,
) -> Result<(), BaseError> {
    let local_agent_id = local_agent_id.trim();
    let remote_agent_id = remote_agent_id.trim();
    if local_agent_id.is_empty() || remote_agent_id.is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            "remote ability expose: local_agent_id and remote_agent_id must not be blank",
        ));
    }
    ensure_lifecycle_hook_installed();
    // READY gate: the facade must be attached (attach's minimal READY
    // semantics — card fetched + registered).
    if get_remote_agent(remote_agent_id).is_none() {
        return Err(build_error(
            StatusCode::AgentGroupAgentNotFound,
            format!("remote ability expose: remote agent '{remote_agent_id}' is not attached"),
        ));
    }
    let card_json = attached_remote_card(remote_agent_id).ok_or_else(|| {
        build_error(
            StatusCode::SysOperationCardParamError,
            format!(
                "remote ability expose: no cached card for '{remote_agent_id}' (not attached via attach_remote_a2a_agent)"
            ),
        )
    })?;
    let card = remote_card_to_agent_card(&card_json, remote_agent_id)?;
    let tool_name = card.name().to_string();
    let agent = get_duplex_react_agent(local_agent_id).ok_or_else(|| {
        build_error(
            StatusCode::AgentGroupAgentNotFound,
            format!(
                "remote ability expose: local agent '{local_agent_id}' not found in the duplex agent registry"
            ),
        )
    })?;
    agent.remove_agent_shared(&tool_name).await?;
    agent.add_agent_shared(card).await?;
    if let Ok(mut state) = exposures().lock() {
        state
            .exposed
            .entry(remote_agent_id.to_string())
            .or_default()
            .insert(local_agent_id.to_string(), tool_name);
    }
    Ok(())
}

/// Remove a previously exposed remote-agent card from a local agent's ability
/// manager. Unknown (local, remote) pair → NotFound-class error (no silent
/// success).
pub async fn remove_remote_ability(
    local_agent_id: &str,
    remote_agent_id: &str,
) -> Result<(), BaseError> {
    let local_agent_id = local_agent_id.trim();
    let remote_agent_id = remote_agent_id.trim();
    if local_agent_id.is_empty() || remote_agent_id.is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            "remote ability remove: local_agent_id and remote_agent_id must not be blank",
        ));
    }
    ensure_lifecycle_hook_installed();
    let tool_name = exposures()
        .lock()
        .ok()
        .and_then(|state| {
            state
                .exposed
                .get(remote_agent_id)
                .and_then(|locals| locals.get(local_agent_id).cloned())
        })
        .ok_or_else(|| {
            build_error(
                StatusCode::AgentGroupAgentNotFound,
                format!(
                    "remote ability remove: remote agent '{remote_agent_id}' is not exposed on local agent '{local_agent_id}'"
                ),
            )
        })?;
    let agent = get_duplex_react_agent(local_agent_id).ok_or_else(|| {
        build_error(
            StatusCode::AgentGroupAgentNotFound,
            format!(
                "remote ability remove: local agent '{local_agent_id}' not found in the duplex agent registry"
            ),
        )
    })?;
    agent.remove_agent_shared(&tool_name).await?;
    if let Ok(mut state) = exposures().lock() {
        if let Some(locals) = state.exposed.get_mut(remote_agent_id) {
            locals.remove(local_agent_id);
            if locals.is_empty() {
                state.exposed.remove(remote_agent_id);
            }
        }
    }
    Ok(())
}

/// The (remote agent_id, tool name) pairs currently exposed on a local agent.
pub fn exposed_remote_agents(local_agent_id: &str) -> Vec<(String, String)> {
    let local_agent_id = local_agent_id.trim();
    let mut out: Vec<(String, String)> = exposures()
        .lock()
        .map(|state| {
            state
                .exposed
                .iter()
                .filter_map(|(remote, locals)| {
                    locals
                        .get(local_agent_id)
                        .map(|tool| (remote.clone(), tool.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Attach-side lifecycle driver. Best-effort per local agent: a local agent
/// that disappeared on its own is skipped (its manager is gone anyway).
struct ExposureLifecycle;

#[async_trait::async_trait]
impl RemoteAbilityLifecycle for ExposureLifecycle {
    async fn on_remote_detached(&self, agent_id: &str) {
        let entries = exposures()
            .lock()
            .ok()
            .and_then(|mut state| state.exposed.remove(agent_id))
            .unwrap_or_default();
        for (local, tool_name) in entries {
            if let Some(agent) = get_duplex_react_agent(&local) {
                let _ = agent.remove_agent_shared(&tool_name).await;
            }
        }
    }

    async fn on_remote_updated(
        &self,
        old_agent_id: Option<&str>,
        new_agent_id: &str,
        card: &Value,
    ) {
        let key = old_agent_id.unwrap_or(new_agent_id);
        let entries = exposures()
            .lock()
            .ok()
            .and_then(|mut state| state.exposed.remove(key))
            .unwrap_or_default();
        if entries.is_empty() {
            return;
        }
        // A card that no longer converts drops the exposures (there is nothing
        // meaningful to show the LLM).
        let Ok(new_card) = remote_card_to_agent_card(card, new_agent_id) else {
            return;
        };
        let new_tool_name = new_card.name().to_string();
        let mut migrated: HashMap<String, String> = HashMap::new();
        for (local, old_tool_name) in entries {
            let Some(agent) = get_duplex_react_agent(&local) else {
                continue;
            };
            let _ = agent.remove_agent_shared(&old_tool_name).await;
            if agent.add_agent_shared(new_card.clone()).await.is_ok() {
                migrated.insert(local, new_tool_name.clone());
            }
        }
        if !migrated.is_empty() {
            if let Ok(mut state) = exposures().lock() {
                state.exposed.insert(new_agent_id.to_string(), migrated);
            }
        }
    }
}

/// Install the attach-side lifecycle hook exactly once (lazy — the first
/// expose/remove installs it; attach/detach are no-ops without exposures).
fn ensure_lifecycle_hook_installed() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        set_remote_ability_lifecycle_hook(Arc::new(ExposureLifecycle));
    });
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap as StdHashMap;
    use std::sync::Arc;

    use serde_json::Value;

    use super::*;
    use crate::duplexagent::agent_registry::{
        register_duplex_react_agent, remove_duplex_react_agent,
    };
    use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
    use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
    use crate::remote_agent_access::remoteclient::attach::{
        detach_remote_a2a_agent, seed_attached_card_for_test,
    };
    use crate::remote_agent_access::remoteclient::{
        register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent, RemoteInvokeResult,
        RemoteStreamFrame,
    };
    use crate::single_agent::ability::AbilityManager;
    use crate::single_agent::agent_card::AgentCard;
    use crate::single_agent::react_agent_config::ReActAgentConfig;

    struct FakeRemoteAgent;

    #[async_trait::async_trait]
    impl A2aCapableRemoteAgent for FakeRemoteAgent {
        fn agent_id(&self) -> &str {
            "linec-remote"
        }
        fn is_streaming_enabled(&self) -> bool {
            true
        }
        async fn invoke(
            &self,
            _inputs: StdHashMap<String, Value>,
            _timeout_seconds: f64,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(StdHashMap::new())
        }
        async fn invoke_streaming(
            &self,
            _inputs: StdHashMap<String, Value>,
            _sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(StdHashMap::new())
        }
        async fn cancel_remote_task(&self, _task_id: &str) -> Result<bool, BaseError> {
            Ok(false)
        }
        async fn stop(&self) -> Result<(), BaseError> {
            Ok(())
        }
    }

    fn remote_card() -> Value {
        serde_json::json!({
            "name": "navi-agent",
            "description": "远端导航助手",
            "skills": [{"name": "路线规划", "description": "规划驾车路线"}]
        })
    }

    /// Seed attach-side state as a successful attach would (no network).
    fn seed_remote(agent_id: &str) {
        let facade: Arc<dyn A2aCapableRemoteAgent> = Arc::new(FakeRemoteAgent);
        register_remote_agent(agent_id, facade);
        seed_attached_card_for_test(agent_id, remote_card());
    }

    async fn offline_duplex_agent(id: &str) -> Arc<DuplexReActAgent> {
        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        let card = AgentCard::new(id, "LineCHost", "line C test host");
        DuplexReActAgent::new(card, ReactRuntimeConfig::new(rc, "sys"), None)
            .await
            .expect("offline duplex agent builds")
    }

    #[tokio::test]
    async fn expose_requires_attached_remote_and_cached_card() {
        // Remote facade missing entirely.
        let err = expose_remote_ability("linec-local-x", "linec-remote-missing")
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentGroupAgentNotFound);

        // Facade registered but no cached card (not attached via attach).
        let facade: Arc<dyn A2aCapableRemoteAgent> = Arc::new(FakeRemoteAgent);
        register_remote_agent("linec-remote-nocard", facade);
        let err = expose_remote_ability("linec-local-x", "linec-remote-nocard")
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::SysOperationCardParamError);
        unregister_remote_agent("linec-remote-nocard");

        // Blank ids are a param error.
        assert!(expose_remote_ability("  ", "linec-remote").await.is_err());
    }

    #[tokio::test]
    async fn expose_unknown_local_agent_is_not_found() {
        seed_remote("linec-remote-a");
        let err = expose_remote_ability("linec-local-missing", "linec-remote-a")
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentGroupAgentNotFound);
        unregister_remote_agent("linec-remote-a");
    }

    #[tokio::test]
    async fn expose_is_idempotent_and_remove_roundtrips() {
        let local = offline_duplex_agent("linec-local-1").await;
        register_duplex_react_agent("linec-local-1", Arc::clone(&local));
        seed_remote("linec-remote-1");

        expose_remote_ability("linec-local-1", "linec-remote-1")
            .await
            .unwrap();
        let infos = local.duplex_ability_manager().list_tool_info();
        assert!(
            infos.iter().any(|t| t.name == "navi-agent"),
            "exposed remote tool visible: {infos:?}"
        );
        // Dispatch bridge: the card resolves as Ability::Agent with the
        // registry key as id.
        match local.duplex_ability_manager().get_ability("navi-agent") {
            Some(crate::agents::Ability::Agent(card)) => {
                assert_eq!(card.id(), "linec-remote-1")
            }
            other => panic!("expected Ability::Agent, got {other:?}"),
        }
        // Repeat expose is idempotent (remove + add, single entry).
        expose_remote_ability("linec-local-1", "linec-remote-1")
            .await
            .unwrap();
        let infos = local.duplex_ability_manager().list_tool_info();
        assert_eq!(
            infos.iter().filter(|t| t.name == "navi-agent").count(),
            1
        );
        assert_eq!(
            exposed_remote_agents("linec-local-1"),
            vec![("linec-remote-1".to_string(), "navi-agent".to_string())]
        );

        remove_remote_ability("linec-local-1", "linec-remote-1")
            .await
            .unwrap();
        assert!(local
            .duplex_ability_manager()
            .get_ability("navi-agent")
            .is_none());
        assert!(exposed_remote_agents("linec-local-1").is_empty());
        // Removing again is an explicit NotFound-class error, not a silent success.
        assert!(remove_remote_ability("linec-local-1", "linec-remote-1")
            .await
            .is_err());

        unregister_remote_agent("linec-remote-1");
        remove_duplex_react_agent("linec-local-1");
    }

    #[tokio::test]
    async fn detach_cascades_exposure_removal() {
        let local = offline_duplex_agent("linec-local-2").await;
        register_duplex_react_agent("linec-local-2", Arc::clone(&local));
        seed_remote("linec-remote-2");
        expose_remote_ability("linec-local-2", "linec-remote-2")
            .await
            .unwrap();
        assert!(local
            .duplex_ability_manager()
            .get_ability("navi-agent")
            .is_some());

        detach_remote_a2a_agent("linec-remote-2").await.unwrap();
        assert!(local
            .duplex_ability_manager()
            .get_ability("navi-agent")
            .is_none());
        assert!(exposed_remote_agents("linec-local-2").is_empty());
        remove_duplex_react_agent("linec-local-2");
    }
}
