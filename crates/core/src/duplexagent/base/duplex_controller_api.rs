//! Narrow duplex-controller surface for capability packages (delegation/mcp)
//! without depending on root-assembly types. Mirrors Java
//! `com.openjiuwen.core.duplexagent.base.DuplexControllerApi`.
//!
//! Java's `getConfig()` returns the base `ControllerConfig` and callers
//! `instanceof`-downcast it to `DuplexControllerConfig` via
//! `DuplexControllerConfigSupport.asDuplex`. Rust structs have no runtime
//! polymorphism, so the trait returns `&DuplexControllerConfig` directly: a
//! `DuplexControllerApi` impl is by definition a duplex controller, so its
//! config is always the duplex config (the base config is reachable via
//! `.base`). The "not a duplex config" case is handled at the
//! controller-resolution step (the publisher's `resolve_duplex_controller`
//! returns `None` when there is no duplex controller), not here.

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::schema::background_completion_query_formatter::BackgroundCompletionQueryFormatter;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
use crate::session::agent_session::TaskScopedAgentSessionApi;
use std::sync::Arc;

/// Narrow controller surface exposed to delegation/mcp capability packages.
///
/// Mirrors Java `DuplexControllerApi`. The publish methods enqueue a synthetic
/// `InputEvent` through the controller's event queue (java's
/// `publishBackgroundDelegationComplete` / `publishRemoteDelegationProgress` /
/// `publishMcpAsyncTaskProgress` are synchronous, fire-and-forget enqueues -
/// the handler runs later on the scheduler thread), so the trait methods are
/// synchronous to match that contract.
pub trait DuplexControllerApi: Send + Sync {
    /// Rust equivalent of the Java `ControllerAccess.card(controller)` →
    /// `Runner.resourceMgr().getAgent(cardId)` reverse lookup: the owning host
    /// agent (bound once by `DuplexReActAgent::init`), or `None` for
    /// embeddings / mocks that never bound one. Lets publish surfaces resolve
    /// the host's `ProgressQueryFormatterSource` for custom U* copy.
    fn host_agent(&self) -> Option<Arc<dyn DuplexHostAgent>> {
        None
    }

    /// The duplex controller config. See module docs for the downcast collapse.
    ///
    /// Returns an owned clone (the controller config lives behind a sync
    /// `RwLock` so a late `set_config` is visible; a `&` borrow would tie the
    /// lifetime to a lock guard that cannot outlive the sync call). The config
    /// is a small value struct, so the clone is cheap.
    fn config(&self) -> DuplexControllerConfig;

    /// Publish a synthetic `InputEvent` folding a completed background
    /// delegation back into the host ReAct loop. `query_formatter` is `None`
    /// when the host supplied no formatter (the controller falls back to
    /// `DefaultBackgroundCompletionQueryFormatter`, mirroring java's single-arg
    /// overload). Unifies java's two- and three-arg overloads.
    fn publish_background_delegation_complete(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: &BackgroundDelegationCompletionPayload,
        query_formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
    );

    /// Publish incremental remote-delegation progress. `query_formatter` is
    /// `None` when the host supplied no formatter (the controller falls back
    /// to `DefaultRemoteDelegationProgressQueryFormatter`, mirroring java's
    /// single-arg overload). Unifies java's two-arg overloads.
    fn publish_remote_delegation_progress(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: &RemoteDelegationProgressPayload,
        query_formatter: Option<&dyn RemoteDelegationProgressQueryFormatter>,
    );

    /// Publish MCP async-task progress. `query_formatter` is `None` when the
    /// host supplied no formatter (the controller falls back to
    /// `DefaultMcpAsyncTaskProgressQueryFormatter`, mirroring java's single-arg
    /// overload). Unifies java's two-arg overloads.
    fn publish_mcp_async_task_progress(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: &McpAsyncTaskProgressPayload,
        query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,
    );
}
