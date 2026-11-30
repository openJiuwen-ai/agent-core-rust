//! Factory facade for the duplex built-in delegation rails - mirrors Java
//! `com.openjiuwen.core.duplexagent.DuplexDelegationRails` (a final class of
//! static factory methods -> a unit struct of associated functions).
//!
//! Bootstrap sets `DuplexControllerConfig` (`railRole` / `enableMcpInputResp` /
//! `allowParallelSessionQueries` / session-UA flags), then
//! `DuplexReActAgent::configure_shared` calls
//! [`DuplexDelegationRails::apply_to`] to install the built-in rails - instead
//! of applications constructing rails directly.
//!
//! Java factory mapping:
//! - `forHost()` -> `RemoteAgentDelegationRail` (SA: remote A2A delegation,
//!   placeholder, U*)
//! - `forWorker()` -> `InFlightLocalToolInterruptRail` (DA: close local tools
//!   after barge)
//! - `forWorkerUaAtomicity(history)` -> worker + `BackgroundHistoryRail`
//!   (gold: exactly these two - **no** AbandonedCall; history is mapped
//!   ISOLATED / FULL_SESSION / SINCE_PLACEHOLDER)
//! - `forParallelSessionQueries()` -> `TaskScopedModelFilterRail`
//! - `forMcpInputResp()` -> `McpInputRespRail` (Path C, gated on
//!   `enableMcpInputResp`)
//!
//! Rust port notes (double-path de-scatter):
//! - Host/worker *delegation* rails are sunk into the core **tool path**: the
//!   `before_tool_call` / `after_tool_call` hooks in `RemoteAgentDelegationRail`
//!   run inside `DuplexAbilityManager.run_single_tool_call`, so there is no
//!   `AgentRail` instance for them to return here (the JVM shell no longer
//!   builds Java twins either).
//! - Background-history / parallel-filter / MCP-input-resp ARE real `AgentRail`s,
//!   installed by [`DuplexDelegationRails::apply_to`] under the matching config
//!   gates. This is the counterpart of the extension `applyStandardDelegationRails`
//!   + the JNI shell's `DuplexDelegationRails` (which returns empty lists /
//!   null so the Java twins do not double-install).

use std::sync::Arc;

use crate::common::exception::BaseError;
use crate::context::context_engine::ContextEngine;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::rails::mcp_input_resp_rail::McpInputRespRail;
use crate::duplexagent::base::{DuplexControllerConfig, RailRole, WorkerBgHistoryMode};
use crate::duplexagent::delegation::in_flight_local_tool_interrupt_rail::InFlightLocalToolInterruptRail;
use crate::duplexagent::delegation::remote_agent_delegation_rail::HostDelegationRail;
use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::react::background_history_rail::{
    BackgroundHistoryMode, BackgroundHistoryRail,
};
use crate::duplexagent::react::task_scoped_model_filter_rail::TaskScopedModelFilterRail;
use crate::agent_base::rail::AgentRail;

/// Public factory - mirrors Java `DuplexDelegationRails`.
pub struct DuplexDelegationRails;

/// Background-history merge mode for [`DuplexDelegationRails::apply_to`] /
/// [`to_worker_bg_history`]. Mirrors the Java facade's `WorkerBgHistory` so
/// demo call sites do not require the `BackgroundHistoryRail.Mode` type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerBgHistory {
    /// No shared-buffer merge (rail is effectively a no-op for history).
    Isolated,
    /// Merge full shared session history after system messages.
    FullSession,
    /// Merge shared history but drop in-flight placeholders.
    SincePlaceholder,
}

impl WorkerBgHistory {
    /// Mirror `WorkerBgHistory.toRailMode()`.
    pub fn to_rail_mode(self) -> BackgroundHistoryMode {
        match self {
            WorkerBgHistory::Isolated => BackgroundHistoryMode::Isolated,
            WorkerBgHistory::FullSession => BackgroundHistoryMode::FullSession,
            WorkerBgHistory::SincePlaceholder => BackgroundHistoryMode::SincePlaceholder,
        }
    }
}

/// Mirror JNI shell `DuplexReActAgent.toWorkerBgHistory`:
/// `WorkerBgHistoryMode` -> facade `WorkerBgHistory`.
pub fn to_worker_bg_history(mode: WorkerBgHistoryMode) -> WorkerBgHistory {
    match mode {
        WorkerBgHistoryMode::Isolated => WorkerBgHistory::Isolated,
        WorkerBgHistoryMode::FullSession => WorkerBgHistory::FullSession,
        WorkerBgHistoryMode::SincePlaceholder => WorkerBgHistory::SincePlaceholder,
    }
}

impl DuplexDelegationRails {
    /// Install the built-in rails on `agent` from its live `config`, tracking
    /// each rail in the agent's auto-rail list (the agent clears those on
    /// reconfigure - see `DuplexReActAgent::clear_auto_delegation_rails`).
    ///
    /// Install order matches extension gold `applyStandardDelegationRails`
    /// (the `next` list is registered in this order):
    /// 1. worker UA-atomicity history (`railRole == WORKER` +
    ///    `enableSessionUaAtomicity`) -> `BackgroundHistoryRail`
    /// 2. `enableMcpInputResp` -> `McpInputRespRail` (Path C)
    /// 3. `allowParallelSessionQueries` -> `TaskScopedModelFilterRail`
    ///
    /// Order matters: `BackgroundHistoryRail` and `McpInputRespRail` both have
    /// platform priority 12, so the tie is resolved by registration order
    /// (stable sort). Gold registers history before MCP; we mirror that. The
    /// host/worker *delegation* rails are now real `AgentRail`s installed here
    /// (per the HOST/WORKER structural-alignment refactor) — no longer sunk
    /// into the core tool path.
    pub async fn apply_to(
        agent: &DuplexReActAgent,
        config: &DuplexControllerConfig,
    ) -> Result<(), BaseError> {
        // Rail install order mirrors extension gold `applyStandardDelegationRails`:
        // 1. host/worker delegation rail(s) by railRole
        // 2. MCP input-resp
        // 3. worker UA background-history
        // 4. parallel session filter
        // Priority-12 ties (history vs MCP) resolved by registration order.
        match config.rail_role() {
            RailRole::Host => {
                agent.auto_register_rail_shared(Self::for_host()).await?;
            }
            RailRole::Worker => {
                if Self::worker_ua_gate(config) {
                    // Mirrors java gold `applyStandardDelegationRails`: WORKER +
                    // UA-atomicity installs `forWorkerUaAtomicity(...)` = the
                    // worker interrupt rail first, then background-history
                    // (registration order preserved).
                    for rail in Self::for_worker_ua_atomicity(
                        Some(to_worker_bg_history(config.worker_bg_history_mode())),
                        agent.context_engine(),
                    ) {
                        agent.auto_register_rail_shared(rail).await?;
                    }
                }
            }
            RailRole::None => {}
        }
        #[cfg(feature = "tools-mcp")]
        if Self::mcp_gate(config) {
            agent
                .auto_register_rail_shared(Self::for_mcp_input_resp())
                .await?;
        }
        if Self::parallel_gate(config) {
            agent
                .auto_register_rail_shared(Self::for_parallel_session_queries())
                .await?;
        }
        Ok(())
    }

    /// 1:1 static factory for the SA host delegation rail - mirrors Java
    /// `forHost()` (returns `RemoteAgentDelegationRail`, priority 22). Rust
    /// wraps the sunk static decision logic in [`HostDelegationRail`].
    pub fn for_host() -> Box<dyn AgentRail> {
        Box::new(HostDelegationRail)
    }

    /// 1:1 static factory for the DA worker interrupt rail - mirrors Java
    /// `forWorker()` (returns `InFlightLocalToolInterruptRail`, priority 21).
    pub fn for_worker() -> Box<dyn AgentRail> {
        Box::new(InFlightLocalToolInterruptRail)
    }

    /// Standard DA UA-atomicity stack — mirrors Java
    /// `forWorkerUaAtomicity(WorkerBgHistory)` exactly: the worker interrupt
    /// rail first, then the background-history rail with the mapped mode
    /// (gold: exactly these two - no AbandonedCall). `None` history defaults
    /// to `ISOLATED`, mirroring java's `history != null ? history :
    /// WorkerBgHistory.ISOLATED` guard.
    pub fn for_worker_ua_atomicity(
        history: Option<WorkerBgHistory>,
        context_engine: Arc<tokio::sync::Mutex<ContextEngine>>,
    ) -> Vec<Box<dyn AgentRail>> {
        let mode = history.unwrap_or(WorkerBgHistory::Isolated);
        vec![
            Self::for_worker(),
            Box::new(BackgroundHistoryRail::new(mode.to_rail_mode(), context_engine)),
        ]
    }

    /// 1:1 static factory for the parallel session-query isolation rail -
    /// mirrors Java `forParallelSessionQueries()`.
    pub fn for_parallel_session_queries() -> Box<dyn AgentRail> {
        Box::new(TaskScopedModelFilterRail::new())
    }

    /// 1:1 static factory for the MCP input-resp rail (Path C) - mirrors Java
    /// `forMcpInputResp()`.
    #[cfg(feature = "tools-mcp")]
    pub fn for_mcp_input_resp() -> Box<dyn AgentRail> {
        Box::new(McpInputRespRail::default())
    }

    /// Whether the config selects the WORKER UA-atomicity stack
    /// (rail_role == Worker && enable_session_ua_atomicity) - the gate for the
    /// background-history rail (mirrors java `forWorkerUaAtomicity`).
    pub fn worker_ua_gate(config: &DuplexControllerConfig) -> bool {
        config.rail_role() == RailRole::Worker && config.enable_session_ua_atomicity()
    }

    /// Whether the config selects the parallel session-query rail
    /// (`allowParallelSessionQueries` - mirrors java `forParallelSessionQueries`).
    pub fn parallel_gate(config: &DuplexControllerConfig) -> bool {
        config.allow_parallel_session_queries()
    }

    /// Whether the config selects the MCP input-resp rail (Path C;
    /// `enableMcpInputResp` - mirrors java `forMcpInputResp`).
    pub fn mcp_gate(config: &DuplexControllerConfig) -> bool {
        config.enable_mcp_input_resp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_bg_history_enum_matches_rail_modes() {
        assert_eq!(
            WorkerBgHistory::Isolated.to_rail_mode(),
            BackgroundHistoryMode::Isolated
        );
        assert_eq!(
            WorkerBgHistory::FullSession.to_rail_mode(),
            BackgroundHistoryMode::FullSession
        );
        assert_eq!(
            WorkerBgHistory::SincePlaceholder.to_rail_mode(),
            BackgroundHistoryMode::SincePlaceholder
        );
    }

    #[test]
    fn to_worker_bg_history_maps_config_modes() {
        assert_eq!(
            to_worker_bg_history(WorkerBgHistoryMode::Isolated),
            WorkerBgHistory::Isolated
        );
        assert_eq!(
            to_worker_bg_history(WorkerBgHistoryMode::FullSession),
            WorkerBgHistory::FullSession
        );
        assert_eq!(
            to_worker_bg_history(WorkerBgHistoryMode::SincePlaceholder),
            WorkerBgHistory::SincePlaceholder
        );
    }

    #[test]
    fn factories_really_produce_rails_with_gold_priority() {
        // Java gold priorities: RemoteAgentDelegationRail = 22,
        // InFlightLocalToolInterruptRail = 21, BackgroundHistoryRail = 12,
        // McpInputRespRail = 12, TaskScopedModelFilterRail = default 50.
        // Rust must match so the priority-tie between history and MCP is
        // broken by registration order, and so the host/worker delegation
        // rails dispatch before the history/MCP rails.
        let engine = Arc::new(tokio::sync::Mutex::new(
            crate::context::context_engine::ContextEngine::new(
                crate::context::context_engine_config::ContextEngineConfig::default(),
            ),
        ));
        assert_eq!(DuplexDelegationRails::for_host().priority(), 22);
        assert_eq!(DuplexDelegationRails::for_worker().priority(), 21);
        // java `forWorkerUaAtomicity` returns the pair [forWorker,
        // BackgroundHistoryRail(mode)] in registration order.
        let stack = DuplexDelegationRails::for_worker_ua_atomicity(
            Some(WorkerBgHistory::Isolated),
            engine,
        );
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0].priority(), 21, "worker interrupt rail first");
        assert_eq!(stack[1].priority(), 12, "background-history rail second");
        // None history defaults to ISOLATED (java `history != null ? …` guard).
        let default_stack = DuplexDelegationRails::for_worker_ua_atomicity(None, Arc::new(
            tokio::sync::Mutex::new(
                crate::context::context_engine::ContextEngine::new(
                    crate::context::context_engine_config::ContextEngineConfig::default(),
                ),
            ),
        ));
        assert_eq!(default_stack.len(), 2);
        #[cfg(feature = "tools-mcp")]
        assert_eq!(DuplexDelegationRails::for_mcp_input_resp().priority(), 12);
        assert_eq!(
            DuplexDelegationRails::for_parallel_session_queries().priority(),
            50
        );
    }

    #[test]
    fn gates_follow_config_flags() {
        let mut config = DuplexControllerConfig::default();
        assert!(!DuplexDelegationRails::worker_ua_gate(&config));
        config.set_rail_role(RailRole::Worker);
        config.set_enable_session_ua_atomicity(true);
        assert!(DuplexDelegationRails::worker_ua_gate(&config));
        config.set_rail_role(RailRole::Host);
        assert!(!DuplexDelegationRails::worker_ua_gate(&config));

        // allow_parallel_session_queries defaults to true (matches java).
        assert!(DuplexDelegationRails::parallel_gate(&config));
        config.set_allow_parallel_session_queries(false);
        assert!(!DuplexDelegationRails::parallel_gate(&config));
        config.set_allow_parallel_session_queries(true);
        assert!(DuplexDelegationRails::parallel_gate(&config));

        assert!(!DuplexDelegationRails::mcp_gate(&config));
        config.set_enable_mcp_input_resp(true);
        assert!(DuplexDelegationRails::mcp_gate(&config));
    }
}
