//! Gated tool-call lifecycle status.
//! Mirrors Java `GatedToolCallStatus` (1:1 file mirror). A gated tool call is
//! one the host has parked pending approval before the MCP server may execute
//! it.

use serde::{Deserialize, Serialize};

/// Lifecycle state of a gated tool call - mirrors Java `GatedToolCallStatus`.
///
/// Serialized as the Java enum `name()` (UPPERCASE) for wire parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum GatedToolCallStatus {
    /// Planned; MCP must not run yet; ReactLoop may await release up to a
    /// timeout.
    Waiting,
    /// SA approved; MCP may run with this callId.
    Approved,
    /// Await timed out; foreground continues without this call; same callId
    /// remains resumable on a later `__GATED_TOOL_APPROVE__`.
    Background,
}

impl Default for GatedToolCallStatus {
    fn default() -> Self {
        Self::Waiting
    }
}
