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
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
use crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::react_round_context as rrc;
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
        // Rust stores each running ReAct turn in its own ModelContext value.
        // A newer turn commits the synthetic T/A into the shared engine and
        // marks this call abandoned, while the older tool callback still sees
        // its pre-barge context snapshot. Java shares the live ModelContext
        // object, so its transcript scan sees the just-committed placeholder.
        // The abandoned-call marker is written only after `commitPlaceholder`
        // succeeds; use it as the equivalent cross-snapshot proof.
        if SupersededHostTaskStore::is_abandoned_call(session, call_id) {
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
/// Java returns a local copy / freshly-built row only - it does NOT write the
/// promotion back into the registry (the caller completes the row right after
/// dispatch anyway). The Java `inputs.extractUserText` is resolved by the
/// caller (rust callers pass the already-extracted `user_query`).
pub fn resolve_effective_delegation(
    delegation: Option<InFlightDelegation>,
    call_id: &str,
    tool_name: &str,
    user_query: Option<&str>,
) -> InFlightDelegation {
    if let Some(d) = delegation {
        if d.is_placeholder_committed() {
            return d;
        }
        return d.with_placeholder_committed(true);
    }
    // Synthesize a committed row (mirrors Java builder fallback: userQuery
    // from the caller + hostTaskId/uaTurnSeq from the round context). build()
    // needs non-blank call_id + tool_name; tool_name may be empty here — fall
    // back to a placeholder name.
    InFlightDelegation::builder()
        .call_id(call_id)
        .tool_name(tool_name)
        .user_query(user_query.map(|s| s.to_string()))
        .host_task_id(rrc::current_host_task_id())
        .ua_turn_seq(rrc::current_host_ua_turn_seq())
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
}

/// Resolve the host `ControllerConfig` for U* / background-completion gates.
/// Mirrors Java `InFlightDelegationRailSupport.resolveControllerConfig`.
///
/// Returns `true` when background-completion events are enabled on the host
/// controller's config (the Java helper returns the `ControllerConfig`; rust
/// callers only need the `enable_background_completion_event` flag, so this
/// narrows to the boolean the callers actually use — the full config is
/// reachable via `host.get_duplex_controller().config()`).
///
/// Java also tries the `ControllerAgent` branch (`controller.getConfig()` may
/// be a `DuplexControllerConfig`). Rust's `ControllerAgent` wraps the plain
/// single-agent `Controller` (never a `DuplexControllerApi`), so that branch
/// resolves to the non-duplex default — flag off.
pub fn is_background_completion_enabled(ctx: &AgentCallbackContext) -> bool {
    ctx.agent
        .and_then(|a| a.as_duplex_host_agent())
        .and_then(|h| h.get_duplex_controller())
        .map(|c| c.config().enable_background_completion_event)
        .or_else(|| {
            // Java `ControllerAgent` branch: never a `DuplexControllerApi`, so
            // the flag resolves to `false` either way (kept explicit so the
            // `instanceof` mirror stays visible).
            ctx.agent.filter(|a| a.is_controller_agent()).map(|_| false)
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abandoned_call_proves_placeholder_across_context_snapshots() {
        let session_id = format!(
            "placeholder-abandoned-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        let session = AgentSessionApi::with_id(Some(&session_id));
        let ctx = AgentCallbackContext::new();
        assert!(!has_committed_synthetic_placeholder(
            &ctx,
            Some(&session),
            "call-1"
        ));

        SupersededHostTaskStore::mark(
            &session,
            Some("host-1"),
            Some(&["call-1".to_string()]),
        );
        assert!(has_committed_synthetic_placeholder(
            &ctx,
            Some(&session),
            "call-1"
        ));

        SupersededHostTaskStore::clear_session(&session_id);
    }
}
