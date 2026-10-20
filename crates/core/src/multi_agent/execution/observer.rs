use std::sync::{Arc, OnceLock, RwLock};

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::common::exception::BaseError;

/// Hook used by the runner's `TeamAgentExecutor` to report agent lifecycle and
/// to obtain the current team turn's cancellation token.
///
/// The observer is called from tokio message-router tasks. Implementations must
/// be fast and must not block on a team/agent run.
pub trait TeamExecutionObserver: Send + Sync {
    /// Called before `Runner::run_agent`; `None` means no active team execution
    /// (the executor should behave exactly as before).
    fn on_agent_start(&self, session_id: &str, agent_id: &str) -> Option<CancellationToken>;

    /// Called after `Runner::run_agent` returns (success or error).
    fn on_agent_end(&self, session_id: &str, agent_id: &str, result: &Result<Value, BaseError>);
}

static OBSERVER: OnceLock<RwLock<Option<Arc<dyn TeamExecutionObserver>>>> = OnceLock::new();

fn observer_slot() -> &'static RwLock<Option<Arc<dyn TeamExecutionObserver>>> {
    OBSERVER.get_or_init(|| RwLock::new(None))
}

/// Install (or clear) the process-wide team execution observer.
pub fn set_team_execution_observer(observer: Option<Arc<dyn TeamExecutionObserver>>) {
    let mut guard = observer_slot()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = observer;
}

/// The installed observer, if any. The executor treats `None` as "not a team
/// run" and skips instrumentation entirely.
pub fn team_execution_observer() -> Option<Arc<dyn TeamExecutionObserver>> {
    observer_slot()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}
