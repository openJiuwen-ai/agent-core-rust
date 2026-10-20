//! Asynchronous team execution ledger.
//!
//! `TeamExecutionService` records team turns, emits supervisor/worker events,
//! supports cancellation/late results, and owns TTL/capacity bounds. The actual
//! team run is host-provided via [`TeamRunner`]; the runner bridge reports
//! agent start/end through [`TeamExecutionObserver`].

pub mod events;
pub mod observer;
pub mod service;
pub mod task;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_l5;

pub use events::{TeamEventSink, TeamExecutionEvent, TeamExecutionEventType};
pub use observer::{set_team_execution_observer, team_execution_observer, TeamExecutionObserver};
pub use service::{
    install_global_observer, GlobalTeamExecutionObserver, TeamExecutionService, TeamRunner,
    MAX_TEAM_TASKS,
};
pub use task::{
    LatePolicy, TeamCancelReason, TeamExecutionErrorCode, TeamExecutionHandle,
    TeamExecutionSnapshot, TeamExecutionStatus, TeamStartRequest,
};
