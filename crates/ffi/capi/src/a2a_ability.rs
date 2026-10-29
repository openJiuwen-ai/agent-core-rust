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
use openjiuwen_core::duplexagent::agent_registry::get_react_agent;
use openjiuwen_core::remote_agent_access::{attached_remote_card, remote_card_to_agent_card};
// `ability_manager_mut` on the `tokio::sync::MutexGuard<ReActAgent>` resolves
// through the `BaseAgent` trait (the `agents` public facade re-exports it).
use openjiuwen_core::agents::BaseAgent;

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

// ——— react 变体（方案六 §3/§4-c）：挂载目标为 react agent registry ——
// 任务间挂载语义：fire-and-forget —— spawn 拿执行锁后走现有 `&mut` 注册
// 方法（幂等：先摘同名卡再挂），锁空闲即完成；撞上运行中的任务则排队到
// 任务结束自动完成，不阻塞调用线程。`list_tool_info` 在每个任务开始时
// 构建工具列表，挂载后的下一个任务自然可见。
//
// 与 duplex 版的差异：detachment 摘卡不走 core 的 lifecycle hook（单槽
// 已被 duplex exposure 占用），由宿主在 detach/offline 编排里显式调用
// `remove_ability_react`。

/// Expose an attached remote A2A agent's card on a local **react** agent's
/// ability manager, so the local agent's planner can see and select the
/// remote capability. Idempotent: a repeated expose refreshes the card.
pub fn expose_ability_react(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a expose_ability_react: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a expose_ability_react: remote_agent_id must not be empty".to_string());
    }
    // READY gate (same precondition as the duplex variant): the remote agent
    // must be attached, which is what caches the card we adapt below.
    let card_json = attached_remote_card(remote_agent_id.trim()).ok_or_else(|| {
        format!(
            "a2a expose_ability_react: no cached card for '{remote_agent_id}' \
             (not attached via openjiuwen_a2a_client_attach)"
        )
    })?;
    let card = remote_card_to_agent_card(&card_json, remote_agent_id.trim())
        .map_err(|e| e.message().to_string())?;
    let tool_name = card.name().to_string();
    let agent = get_react_agent(local_agent_id.trim()).ok_or_else(|| {
        format!(
            "a2a expose_ability_react: local agent '{local_agent_id}' not found \
             in the react agent registry"
        )
    })?;
    let _ = shared_runtime().spawn(async move {
        let mut guard = agent.lock().await;
        // Idempotent refresh: drop a stale same-name card first, then add.
        guard.ability_manager_mut().remove_ability(&tool_name);
        guard.ability_manager_mut().add_agent(card);
    });
    Ok(())
}

/// Remove a previously exposed remote-agent card from a local **react**
/// agent's ability manager. The remote must still be attached (the tool
/// name is recomputed from its cached card); unknown pair is an explicit
/// error, not a silent success.
pub fn remove_ability_react(local_agent_id: &str, remote_agent_id: &str) -> Result<(), String> {
    if local_agent_id.trim().is_empty() {
        return Err("a2a remove_ability_react: local_agent_id must not be empty".to_string());
    }
    if remote_agent_id.trim().is_empty() {
        return Err("a2a remove_ability_react: remote_agent_id must not be empty".to_string());
    }
    let card_json = attached_remote_card(remote_agent_id.trim()).ok_or_else(|| {
        format!(
            "a2a remove_ability_react: no cached card for '{remote_agent_id}' \
             (not attached via openjiuwen_a2a_client_attach)"
        )
    })?;
    let card = remote_card_to_agent_card(&card_json, remote_agent_id.trim())
        .map_err(|e| e.message().to_string())?;
    let tool_name = card.name().to_string();
    let agent = get_react_agent(local_agent_id.trim()).ok_or_else(|| {
        format!(
            "a2a remove_ability_react: local agent '{local_agent_id}' not found \
             in the react agent registry"
        )
    })?;
    let _ = shared_runtime().spawn(async move {
        let mut guard = agent.lock().await;
        guard.ability_manager_mut().remove_ability(&tool_name);
    });
    Ok(())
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
    fn expose_react_unknown_remote_is_not_found() {
        // No remote agent registered under this id: the READY gate rejects
        // with a NotFound-class message before touching any registry.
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
