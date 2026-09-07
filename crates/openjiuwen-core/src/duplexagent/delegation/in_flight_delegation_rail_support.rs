//! Shared helpers for [`RemoteAgentDelegationRail`] and
//! [`InFlightLocalToolInterruptRail`] — mirrors Java
//! `InFlightDelegationRailSupport` (non-public utility class).
//!
//! Four static helpers extracted to mirror the Java sibling class so the two
//! rail implementations share one place for: placeholder probe, effective
//! in-flight row resolution, host controller-config resolution, and the
//! suppress-tool-result + force-finish handoff.
//!
//! Rust difference: Java passes `AgentCallbackContext` (carries agent +
//! inputs + context + extra); rust [`AgentCallbackContext`] is the same
//! surface (agent/session/context/inputs/extra + force-finish request), so
//! the helpers take `&AgentCallbackContext` / `&mut AgentCallbackContext`
//! mirroring the Java `ctx` parameter.
//!
//! [`RemoteAgentDelegationRail`]: crate::duplexagent::delegation::remote_agent_delegation_rail::RemoteAgentDelegationRail
//! [`InFlightLocalToolInterruptRail`]: crate::duplexagent::delegation::in_flight_local_tool_interrupt_rail::InFlightLocalToolInterruptRail
//! [`AgentCallbackContext`]: crate::single_agent::rail::AgentCallbackContext

use serde_json::Value;

use crate::duplexagent::base::{DuplexControllerApi, DuplexHostAgent};
use crate::duplexagent::delegation::in_flight_delegation::InFlightDelegation;
use crate::duplexagent::delegation::in_flight_delegation_live_store::InFlightDelegationLiveStore;
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::{AgentCallbackContext, AgentRef};

/// Whether a synthetic in-flight `T*A*` placeholder has already been committed
/// for `call_id`. Mirrors Java
/// `InFlightDelegationRailSupport.hasCommittedSyntheticPlaceholder`.
///
/// A registry flag OR (fallback) a transcript scan: the placeholder may have
/// been committed into the model context (synthetic `ToolMessage` carrying
/// `METADATA_SYNTHETIC` + `METADATA_IN_FLIGHT`) while the registry row was
/// subsequently completed / never visible in this rail's snapshot. Java scans
/// `ModelContext.messages` for that marker; rust mirrors both so the promote-
/// after-message case (host rail `probePlaceholder`) works like the gold.
pub fn has_committed_synthetic_placeholder(
    ctx: &AgentCallbackContext,
    session: Option<&AgentSessionApi>,
    call_id: &str,
) -> bool {
    if call_id.is_empty() {
        return false;
    }
    if let Some(session) = session {
        if InFlightDelegationRegistry::get(session, call_id)
            .is_some_and(|d| d.is_placeholder_committed())
        {
            return true;
        }
    }
    // Registry miss / flag cleared — fall back to the message-metadata probe
    // (Java's only source; rust treats the registry as authoritative when it
    // still has the row, and the transcript as the tie-breaker when it does
    // not). A synthetic in-flight ToolMessage with this call_id proves the
    // placeholder was committed even after `complete()` dropped the row.
    let Some(model_context) = ctx.context.and_then(|c| c.as_model_context()) else {
        return false;
    };
    model_context.get_messages().iter().any(|m| {
        m.role == "tool" && m.tool_call_id.as_deref() == Some(call_id) && {
            let meta = m.metadata.as_ref().and_then(|v| v.as_object());
            meta.is_some_and(|mm| {
                mm.get(InFlightDelegationKeys::METADATA_SYNTHETIC)
                    .and_then(|v| v.as_bool())
                    == Some(true)
                    && mm.get(InFlightDelegationKeys::METADATA_IN_FLIGHT)
                        .and_then(|v| v.as_bool())
                        == Some(true)
            })
        }
    })
}

/// Resolve the effective in-flight delegation row for settle-after-placeholder:
/// reuse the existing row (mark placeholder-committed if needed), or synthesize
/// a committed row from call id / tool / args when the registry entry is gone.
/// Mirrors Java `InFlightDelegationRailSupport.resolveEffectiveDelegation`.
///
/// Rust: the live store's `mark_placeholder_committed` promotes an existing row;
/// when no row exists, one is synthesized via the live-store merge path (the
/// registry's `get_or_create` equivalent). The Java `inputs.extractUserText`
/// is resolved by the caller (rust callers pass the already-extracted
/// `user_query`).
pub fn resolve_effective_delegation(
    session: &AgentSessionApi,
    delegation: Option<InFlightDelegation>,
    call_id: &str,
    tool_name: &str,
    user_query: Option<&str>,
) -> InFlightDelegation {
    if let Some(d) = delegation {
        if d.is_placeholder_committed() {
            return d;
        }
        InFlightDelegationLiveStore::mark_placeholder_committed(session.session_id(), call_id);
        return InFlightDelegationRegistry::get(session, call_id)
            .unwrap_or_else(|| d.with_placeholder_committed(true));
    }
    // Synthesize a committed row (mirrors Java builder fallback).
    let _ = user_query;
    InFlightDelegationLiveStore::mark_placeholder_committed(session.session_id(), call_id);
    InFlightDelegationRegistry::get(session, call_id).unwrap_or_else(|| {
        // Synthesize a minimal committed row (mirrors Java builder fallback).
        // build() needs call_id + tool_name; tool_name was already passed but
        // may be empty here — fall back to a placeholder name.
        InFlightDelegation::builder()
            .call_id(call_id)
            .tool_name(tool_name)
            .placeholder_committed(true)
            .build()
            .unwrap_or_else(|_| {
                InFlightDelegation::builder()
                    .call_id(call_id)
                    .tool_name("__synthesized__")
                    .placeholder_committed(true)
                    .build()
                    .expect("synthesized delegation with non-empty call_id + tool_name builds")
            })
    })
}

/// Resolve the host `ControllerConfig` for U* / background-completion gates.
/// Mirrors Java `InFlightDelegationRailSupport.resolveControllerConfig`.
///
/// Returns `true` when background-completion events are enabled on the host
/// controller's config (the Java helper returns the `ControllerConfig`; rust
/// callers only need the `enable_background_completion_event` flag, so this
/// narrows to the boolean the callers actually use — the full config is
/// reachable via `host.get_duplex_controller().config()`).
pub fn is_background_completion_enabled(ctx: &AgentCallbackContext) -> bool {
    ctx.agent
        .and_then(|a| a.as_duplex_host_agent())
        .and_then(|h| h.get_duplex_controller())
        .map(|c| c.config().enable_background_completion_event)
        .unwrap_or(false)
}

/// Drop foreground tool msg/result, set the suppress flag, and force-finish
/// the host turn with a handoff payload so deferred settle can open U* instead
/// of treating this as a normal T. Mirrors Java
/// `InFlightDelegationRailSupport.suppressToolResultAndForceFinish`.
pub fn suppress_tool_result_and_force_finish(ctx: &mut AgentCallbackContext) {
    // Clear the tool result/inputs so the foreground T is dropped (mirrors
    // Java `inputs.setToolMsg(null); inputs.setToolResult(null);`).
    ctx.inputs = Value::Null;
    ctx.extra
        .insert(InFlightDelegationKeys::SUPPRESS_TOOL_RESULT.to_string(), Value::Bool(true));
    ctx.request_force_finish(BackgroundDelegationHandoff::force_finish_result().into());
}
