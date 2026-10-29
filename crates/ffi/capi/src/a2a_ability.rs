//! A2A remote-ability exposure C ABI surface — expose/remove an attached
//! remote agent's card on a local agent's ability manager.
//!
//! Two variants share one in-file orchestration:
//! - the **duplex** variant targets the duplex agent registry (agents created
//!   via `openjiuwen_duplex_agent_new`) and mounts synchronously through the
//!   manager's `&self` shared inbox;
//! - the **react** variant targets the react agent registry (agents created
//!   via `openjiuwen_react_agent_new`) and mounts fire-and-forget behind the
//!   per-agent execution lock (task-boundary mounting semantics).
//!
//! Card fetch/convert reuse the agent-agnostic shared functions
//! (`attached_remote_card` / `remote_card_to_agent_card` on
//! `remote_agent_access`); the exposure bookkeeping and the attach-side
//! lifecycle hook (detach cascades removal for BOTH agent kinds) live here in
//! the host layer — the core `duplexagent` module carries no exposure
//! orchestration of its own.
//!
//! `local_agent_id` must name an agent already registered in the matching
//! core registry; `remote_agent_id` must name an already-attached remote
//! agent (see `openjiuwen_a2a_client_attach`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Once, OnceLock};

use openjiuwen_core::agents::{BaseAgent, AgentCard};
use openjiuwen_core::duplexagent::agent_registry::get_duplex_react_agent;
use openjiuwen_core::agents::agent_registry::get_react_agent;
use openjiuwen_core::remote_agent_access::{
    attached_remote_card, remote_card_to_agent_card, set_remote_ability_lifecycle_hook,
    RemoteAbilityLifecycle,
};

use crate::runtime::shared_runtime;

// ---------------------------------------------------------------------------
// Exposure bookkeeping
// ---------------------------------------------------------------------------

/// (remote agent id) -> (local agent id -> exposed tool name). Drives the
/// detach cascade and the card-update migration for both agent kinds.
#[derive(Default)]
struct ExposureState {
    exposed: HashMap<String, HashMap<String, String>>,
}

fn exposures() -> &'static Mutex<ExposureState> {
    static STATE: OnceLock<Mutex<ExposureState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ExposureState::default()))
}

/// Record an exposure pair (idempotent overwrite per (remote, local)).
fn record_exposure(remote_agent_id: &str, local_agent_id: &str, tool_name: &str) {
    if let Ok(mut state) = exposures().lock() {
        state
            .exposed
            .entry(remote_agent_id.to_string())
            .or_default()
            .insert(local_agent_id.to_string(), tool_name.to_string());
    }
}

/// Drop one (remote, local) pair; prunes the empty outer entry.
fn drop_exposure(remote_agent_id: &str, local_agent_id: &str) {
    if let Ok(mut state) = exposures().lock() {
        if let Some(locals) = state.exposed.get_mut(remote_agent_id) {
            locals.remove(local_agent_id);
            if locals.is_empty() {
                state.exposed.remove(remote_agent_id);
            }
        }
    }
}

/// Shared orchestration: fetch the cached remote card and convert it to a
/// core `AgentCard`. Both variants resolve through this so the card rules
/// cannot drift.
fn resolve_exposed_card(remote_agent_id: &str) -> Result<(AgentCard, String), String> {
    let card_json = attached_remote_card(remote_agent_id).ok_or_else(|| {
        format!(
            "a2a expose: no cached card for '{remote_agent_id}' \
             (not attached via openjiuwen_a2a_client_attach)"
        )
    })?;
    let card = remote_card_to_agent_card(&card_json, remote_agent_id)
        .map_err(|e| e.message().to_string())?;
    let tool_name = card.name().to_string();
    Ok((card, tool_name))
}

// ---------------------------------------------------------------------------
// Lifecycle hook: detach cascades removal for both agent kinds
// ---------------------------------------------------------------------------

/// Attach-side lifecycle driver. Best-effort per local agent: an agent that
/// disappeared on its own is skipped (its manager is gone anyway).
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
            unmount_card(&local, &tool_name).await;
        }
    }

    async fn on_remote_updated(
        &self,
        old_agent_id: Option<&str>,
        new_agent_id: &str,
        card: &serde_json::Value,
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
        // A card that no longer converts drops the exposures (there is
        // nothing meaningful to show the LLM).
        let Ok(new_card) = remote_card_to_agent_card(card, new_agent_id) else {
            return;
        };
        let new_tool_name = new_card.name().to_string();
        let mut migrated: HashMap<String, String> = HashMap::new();
        for (local, old_tool_name) in entries {
            unmount_card(&local, &old_tool_name).await;
            if mount_card(&local, new_card.clone()).await {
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

/// Remove a card by tool name from whichever registry holds the local agent
/// (duplex first, then react — ids are not expected to collide across the
/// two registries). Returns true when a live agent was found.
async fn unmount_card(local_agent_id: &str, tool_name: &str) -> bool {
    if let Some(agent) = get_duplex_react_agent(local_agent_id) {
        agent.remove_agent_shared(tool_name).await;
        return true;
    }
    if let Some(agent) = get_react_agent(local_agent_id) {
        let mut guard = agent.lock().await;
        guard.ability_manager_mut().remove_ability(tool_name);
        return true;
    }
    false
}

/// Mount a card on whichever registry holds the local agent (duplex first,
/// then react). Returns true when a live agent was found.
async fn mount_card(local_agent_id: &str, card: AgentCard) -> bool {
    if let Some(agent) = get_duplex_react_agent(local_agent_id) {
        // Idempotent refresh: drop a stale same-name card first, then add.
        agent.remove_agent_shared(card.name()).await;
        return agent.add_agent_shared(card).await.is_ok();
    }
    if let Some(agent) = get_react_agent(local_agent_id) {
        let tool_name = card.name().to_string();
        let mut guard = agent.lock().await;
        guard.ability_manager_mut().remove_ability(&tool_name);
        guard.ability_manager_mut().add_agent(card);
        return true;
    }
    false
}

/// Install the attach-side lifecycle hook exactly once (lazy — the first
/// expose/remove installs it; attach/detach are no-ops without exposures).
fn ensure_lifecycle_hook_installed() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        set_remote_ability_lifecycle_hook(Arc::new(ExposureLifecycle));
    });
}

// ---------------------------------------------------------------------------
// Duplex variant: synchronous mount through the shared inbox
// ---------------------------------------------------------------------------

/// Expose an attached remote A2A agent's card on a local **duplex** agent's
/// ability manager, so the local agent's planner can see and select the
/// remote capability. Idempotent: a repeated expose refreshes the card.
pub fn expose_ability(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a expose_ability: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a expose_ability: remote_agent_id must not be empty".to_string());
    }
    ensure_lifecycle_hook_installed();
    let (card, tool_name) = resolve_exposed_card(remote_agent_id.trim())?;
    let local = local_agent_id.trim().to_string();
    // Registry presence gate first, so a blank local id is a NotFound (not a
    // silent skip).
    if get_duplex_react_agent(&local).is_none() {
        return Err(format!(
            "a2a expose_ability: local agent '{local}' not found in the duplex agent registry"
        ));
    }
    shared_runtime()
        .block_on(mount_card(&local, card))
        .then_some(())
        .ok_or_else(|| {
            format!("a2a expose_ability: local agent '{local}' not found in the duplex agent registry")
        })?;
    record_exposure(remote_agent_id.trim(), &local, &tool_name);
    Ok(())
}

/// Remove a previously exposed remote-agent card from a local **duplex**
/// agent's ability manager. An unknown (local, remote) pair is an explicit
/// error, not a silent success.
pub fn remove_ability(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a remove_ability: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a remove_ability: remote_agent_id must not be empty".to_string());
    }
    ensure_lifecycle_hook_installed();
    let local = local_agent_id.trim().to_string();
    let remote = remote_agent_id.trim().to_string();
    let tool_name = exposures()
        .lock()
        .ok()
        .and_then(|state| {
            state
                .exposed
                .get(&remote)
                .and_then(|locals| locals.get(&local).cloned())
        })
        .ok_or_else(|| {
            format!(
                "a2a remove_ability: remote agent '{remote}' is not exposed on local agent '{local}'"
            )
        })?;
    shared_runtime()
        .block_on(unmount_card(&local, &tool_name))
        .then_some(())
        .ok_or_else(|| {
            format!("a2a remove_ability: local agent '{local}' not found in the duplex agent registry")
        })?;
    drop_exposure(&remote, &local);
    Ok(())
}

// ---------------------------------------------------------------------------
// React variant: fire-and-forget mount behind the execution lock
// ---------------------------------------------------------------------------

/// Expose an attached remote A2A agent's card on a local **react** agent's
/// ability manager (task-boundary mounting: the spawned task takes the
/// per-agent execution lock, so the mount completes immediately between
/// tasks and queues behind a running one — the calling thread never blocks).
/// Idempotent: a repeated expose refreshes the card. Detach cascades the
/// removal through the shared lifecycle hook.
pub fn expose_ability_react(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a expose_ability_react: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a expose_ability_react: remote_agent_id must not be empty".to_string());
    }
    ensure_lifecycle_hook_installed();
    let (card, tool_name) = resolve_exposed_card(remote_agent_id.trim())?;
    let local = local_agent_id.trim().to_string();
    let agent = get_react_agent(&local).ok_or_else(|| {
        format!(
            "a2a expose_ability_react: local agent '{local}' not found \
             in the react agent registry"
        )
    })?;
    // Record BEFORE the async mount so an early detach still unmounts.
    record_exposure(remote_agent_id.trim(), &local, &tool_name);
    let _ = shared_runtime().spawn(async move {
        let mut guard = agent.lock().await;
        // Idempotent refresh: drop a stale same-name card first, then add.
        guard.ability_manager_mut().remove_ability(&tool_name);
        guard.ability_manager_mut().add_agent(card);
    });
    Ok(())
}

/// Remove a previously exposed remote-agent card from a local **react**
/// agent's ability manager (fire-and-forget, same task-boundary semantics).
/// The remote must still be attached or previously exposed for the pair to
/// resolve; unknown pair is an explicit error, not a silent success.
pub fn remove_ability_react(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a remove_ability_react: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a remove_ability_react: remote_agent_id must not be empty".to_string());
    }
    ensure_lifecycle_hook_installed();
    let local = local_agent_id.trim().to_string();
    let remote = remote_agent_id.trim().to_string();
    // Prefer the bookkeeping (covers a detached remote whose cached card is
    // gone); fall back to recomputing from the cached card.
    let tool_name = exposures()
        .lock()
        .ok()
        .and_then(|state| {
            state
                .exposed
                .get(&remote)
                .and_then(|locals| locals.get(&local).cloned())
        })
        .or_else(|| {
            attached_remote_card(&remote)
                .and_then(|card_json| remote_card_to_agent_card(&card_json, &remote).ok())
                .map(|card| card.name().to_string())
        })
        .ok_or_else(|| {
            format!(
                "a2a remove_ability_react: remote agent '{remote}' is not exposed \
                 on local agent '{local}'"
            )
        })?;
    let agent = get_react_agent(&local).ok_or_else(|| {
        format!(
            "a2a remove_ability_react: local agent '{local}' not found \
             in the react agent registry"
        )
    })?;
    drop_exposure(&remote, &local);
    let _ = shared_runtime().spawn(async move {
        let mut guard = agent.lock().await;
        guard.ability_manager_mut().remove_ability(&tool_name);
    });
    Ok(())
}

/// The (remote agent id, tool name) pairs currently exposed on a local
/// agent (either kind), sorted. Host-facing introspection for tests/tools.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expose_rejects_blank_ids() {
        assert!(expose_ability("  ", "remote-1").is_err());
        assert!(expose_ability("local-1", "  ").is_err());
        assert!(expose_ability("", "").is_err());
    }

    #[test]
    fn remove_rejects_blank_ids() {
        assert!(remove_ability("  ", "remote-1").is_err());
        assert!(remove_ability("local-1", "  ").is_err());
        assert!(remove_ability("", "").is_err());
    }

    #[test]
    fn expose_react_rejects_blank_ids() {
        assert!(expose_ability_react("  ", "remote-1").is_err());
        assert!(expose_ability_react("local-1", "  ").is_err());
        assert!(expose_ability_react("", "").is_err());
    }

    #[test]
    fn remove_react_rejects_blank_ids() {
        assert!(remove_ability_react("  ", "remote-1").is_err());
        assert!(remove_ability_react("local-1", "  ").is_err());
        assert!(remove_ability_react("", "").is_err());
    }

    #[test]
    fn expose_unknown_remote_is_not_found() {
        // No remote agent registered under this id: the READY gate rejects
        // with a NotFound-class message before touching any registry.
        let err = expose_ability("capi-test-local-x", "capi-test-remote-missing").unwrap_err();
        assert!(
            err.contains("capi-test-remote-missing"),
            "error must name the missing remote agent: {err}"
        );
    }

    #[test]
    fn remove_unknown_pair_is_not_found() {
        // Nothing was ever exposed for this pair: remove is an explicit
        // NotFound-class error, not a silent success.
        let err = remove_ability("capi-test-local-x", "capi-test-remote-missing").unwrap_err();
        assert!(
            err.contains("capi-test-remote-missing"),
            "error must name the remote agent: {err}"
        );
    }

    #[test]
    fn expose_react_unknown_remote_is_not_found() {
        let err = expose_ability_react("capi-test-local-x", "capi-test-remote-missing")
            .unwrap_err();
        assert!(
            err.contains("capi-test-remote-missing"),
            "error must name the missing remote agent: {err}"
        );
    }

    #[test]
    fn remove_react_unknown_remote_is_not_found() {
        let err = remove_ability_react("capi-test-local-x", "capi-test-remote-missing")
            .unwrap_err();
        assert!(
            err.contains("capi-test-remote-missing"),
            "error must name the remote agent: {err}"
        );
    }

    #[test]
    fn exposed_remote_agents_empty_without_exposures() {
        assert!(exposed_remote_agents("capi-test-local-x").is_empty());
    }

    /// Full-chain roundtrip: a real attach through a one-shot fake well-known
    /// server → expose on a registered duplex agent → detach cascades the
    /// removal via the lifecycle hook. This is the regression net for the
    /// exposure orchestration.
    #[test]
    fn duplex_expose_and_detach_cascade_roundtrip() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        use openjiuwen_core::agents::{AgentCard, ReActConfig};
        use openjiuwen_core::duplexagent::agent_registry::register_duplex_react_agent;
        use openjiuwen_core::duplexagent::react::ReactRuntimeConfig;
        use openjiuwen_core::duplexagent::DuplexReActAgent;
        use openjiuwen_core::remote_agent_access::{
            attach_remote_a2a_agent, detach_remote_a2a_agent, RemoteA2aAttachConfig,
        };

        // 1. One-shot fake well-known card server.
        let card_body = r#"{"name":"navi-agent","description":"remote helper","skills":[]}"#;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                // Drain the request head best-effort, then answer once.
                let mut buf = [0u8; 1024];
                let _ = conn.read(&mut buf);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    card_body.len(),
                    card_body
                );
                let _ = conn.write_all(resp.as_bytes());
            }
        });

        // 2. Attach — the real entry, fetching the card through the fake server.
        let mut cfg = RemoteA2aAttachConfig::default();
        cfg.endpoint = format!("http://127.0.0.1:{port}");
        cfg.agent_id = Some("casc-remote".to_string());
        shared_runtime()
            .block_on(attach_remote_a2a_agent(cfg))
            .expect("attach fetches the fake card");

        // 3. Offline duplex local agent, registered like the C ABI would.
        let mut rc = ReActConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        let agent = shared_runtime()
            .block_on(DuplexReActAgent::new(
                AgentCard::new("casc-local", "casc", "cascade test host"),
                ReactRuntimeConfig::new(rc, "sys"),
                None,
            ))
            .expect("offline duplex agent builds");
        register_duplex_react_agent("casc-local", agent);

        // 4. Expose: the remote card becomes a bookkept exposure.
        expose_ability("casc-local", "casc-remote").expect("expose mounts the card");
        assert_eq!(
            exposed_remote_agents("casc-local"),
            vec![("casc-remote".to_string(), "navi-agent".to_string())]
        );

        // 5. Detach cascades the removal through the lifecycle hook.
        shared_runtime()
            .block_on(detach_remote_a2a_agent("casc-remote"))
            .expect("detach");
        assert!(
            exposed_remote_agents("casc-local").is_empty(),
            "detach must cascade exposure removal"
        );
        server.join().ok();
    }
}
