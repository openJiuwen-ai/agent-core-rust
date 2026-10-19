//! Remote-delegation progress `stage` wire values — java
//! `RemoteDelegationProgressPayload` STAGE_* constants. Single source of
//! truth shared by the duplexagent payload (which keeps alias constants) and
//! the a2a client / server faces, so the client face need not depend on
//! `duplexagent`.

/// Mid-flight progress frame.
pub const STAGE_WORKING: &str = "working";
/// The remote agent needs user input before proceeding.
pub const STAGE_INPUT_REQUIRED: &str = "input_required";
/// Delegation finished successfully.
pub const STAGE_COMPLETED: &str = "completed";
/// Delegation was cancelled.
pub const STAGE_CANCELLED: &str = "cancelled";
/// Delegation failed.
pub const STAGE_FAILED: &str = "failed";
