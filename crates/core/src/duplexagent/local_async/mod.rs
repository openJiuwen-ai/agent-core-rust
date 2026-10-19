//! Local async tool / full-duplex core primitives.
//!
//! P1 skeleton: types + API surface. Behaviour lands incrementally; the L1
//! tests in `tests.rs` are the executable specification and are expected to be
//! red until the corresponding implementation lands.

pub mod events;
pub mod merge;
pub mod registry;
pub mod runtime;
pub mod task;

#[cfg(test)]
mod tests;

pub use events::{
    AsyncToolEventSink, LocalAsyncToolEvent, LocalAsyncToolEventType,
};
pub use merge::{
    DefaultMergePolicy, LateResultDecision, LateResultPolicy, LateResultReconciler, MergeArrival,
    MergeDecision, MergeDecisionAction, MergeEmitPlan, MergePolicy, MergeSettings,
    MergeWindowCoordinator, MergeWindowSnapshot, MergeWindowStatus,
};
pub use registry::{CompletionInfo, LocalAsyncToolRegistry};
pub use runtime::LocalAsyncToolService;
pub use task::{
    AsyncToolCompletion, AsyncToolFailure, AsyncToolHandle, AsyncToolProgress,
    AsyncToolSnapshot, CancelReason, LocalAsyncToolErrorCode, LocalAsyncToolStatus,
    StartAsyncToolRequest,
};
