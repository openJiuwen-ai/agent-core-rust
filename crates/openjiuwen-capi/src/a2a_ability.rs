//! A2A remote-ability exposure C ABI surface — expose/remove a remote agent's
//! card on a local duplex agent's ability manager (方案一线 C).
//!
//! Thin wrappers over the core entries
//! (`duplexagent::ability::remote_ability_exposure::{expose_remote_ability,
//! remove_remote_ability}`): both `block_on` the core async fn on the shared
//! tokio runtime ([`crate::runtime::shared_runtime`]); like the agent invoke
//! path, these functions must not be called from a tokio runtime worker
//! thread.
//!
//! `local_agent_id` must name an agent already registered in the core duplex
//! registry (i.e. created via `openjiuwen_duplex_agent_new`);
//! `remote_agent_id` must name an already-attached remote agent (see
//! `openjiuwen_a2a_client_attach`).

use openjiuwen_core::duplexagent::ability::remote_ability_exposure::{
    expose_remote_ability, remove_remote_ability,
};

use crate::runtime::shared_runtime;

/// Expose an attached remote A2A agent's card on a local duplex agent's
/// ability manager, so the local agent's planner can see and select the
/// remote capability. Idempotent: a repeated expose refreshes the card.
pub fn expose_ability(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a expose_ability: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a expose_ability: remote_agent_id must not be empty".to_string());
    }
    shared_runtime()
        .block_on(expose_remote_ability(local_agent_id, remote_agent_id))
        .map_err(|e| e.message().to_string())
}

/// Remove a previously exposed remote-agent card from a local duplex agent's
/// ability manager. An unknown (local, remote) pair is an explicit error, not
/// a silent success.
pub fn remove_ability(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a remove_ability: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a remove_ability: remote_agent_id must not be empty".to_string());
    }
    shared_runtime()
        .block_on(remove_remote_ability(local_agent_id, remote_agent_id))
        .map_err(|e| e.message().to_string())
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
    fn expose_unknown_remote_is_not_found() {
        // No remote agent registered under this id: the core expose entry
        // fails with a NotFound-class error before touching any registry.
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
}
