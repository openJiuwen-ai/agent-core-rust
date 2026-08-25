/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;

import java.util.Set;

/**
 * Rust → JVM mirror for barge T*A* placeholder commits.
 *
 * <p>Rust {@code InFlightPlaceholderService} owns the real placeholder write;
 * JNI rails read a separate JVM {@link InFlightDelegationRegistry}. This bridge
 * dual-writes the JVM live index + {@link SupersededHostTaskStore} and emits the
 * same {@code [BARGE-PLACEHOLDER]} JUL line as extension Java.
 *
 * <p><b>No {@code ForwardingAgentSessionApi}</b>: persisting via
 * {@code nativeUpdateStateBySessionId} from inside Rust {@code commit_placeholders}
 * (streamCb worker, often still holding {@code context_engine}) re-enters the
 * tokio runtime through {@code runtime_spawn_join} and hangs — barge never
 * reaches {@code ParallelCoordinator} / {@code [EXECUTOR] route llm_fallback}.
 * Rust session state is already authoritative; JVM in-memory stores are enough
 * for Java {@code afterToolCall} dual-read.
 */
public final class JniBargeMirrorBridge {

    private JniBargeMirrorBridge() {
    }

    /**
     * Mirror rust-side {@code RemoteAgentDelegationRail} writes into the JVM
     * live index. Pending rows live in JVM instance state and are covered by
     * the read-side Rust fallback in {@code PendingRemoteDelegationStore},
     * so {@code pending_saved} / {@code pending_cleared} are no-ops here.
     */
    public static void onDelegationMirror(
            String kind, String sessionId, String callId, String toolName, String extra) {
        if (kind == null || sessionId == null || sessionId.isBlank()) {
            return;
        }
        switch (kind) {
            case "delegation_registered" -> {
                if (callId == null || callId.isBlank()) {
                    return;
                }
                String tool = (toolName != null && !toolName.isBlank()) ? toolName : "unknown-agent";
                InFlightDelegation existing = InFlightDelegationLiveStore.get(sessionId, callId);
                if (existing == null) {
                    InFlightDelegationLiveStore.upsert(
                            sessionId,
                            InFlightDelegation.builder()
                                    .callId(callId)
                                    .toolName(tool)
                                    .build());
                }
            }
            case "delegation_completed" -> {
                if (callId != null && !callId.isBlank()) {
                    InFlightDelegationLiveStore.remove(sessionId, callId);
                }
            }
            default -> {
                // pending_saved / pending_cleared: covered by the Rust read
                // fallback; nothing to write here.
            }
        }
    }

    /**
     * Called from Rust after a synthetic T*A* placeholder is committed.
     */
    public static void onPlaceholderCommitted(
            String sessionId, String callId, String toolName, String hostTaskId) {
        if (sessionId == null || sessionId.isBlank() || callId == null || callId.isBlank()) {
            return;
        }
        String tool = (toolName != null && !toolName.isBlank()) ? toolName : "unknown-agent";
        String host = hostTaskId != null ? hostTaskId : "";
        InFlightDelegation existing = InFlightDelegationLiveStore.get(sessionId, callId);
        if (existing == null) {
            InFlightDelegationLiveStore.upsert(
                    sessionId,
                    InFlightDelegation.builder()
                            .callId(callId)
                            .toolName(tool)
                            .hostTaskId(host.isBlank() ? null : host)
                            .placeholderCommitted(true)
                            .build());
        } else {
            InFlightDelegationLiveStore.markPlaceholderCommitted(sessionId, callId);
        }
        // In-memory supersede only (skip session.persist → nativeUpdateState).
        SupersededHostTaskStore.markMemoryOnly(
                sessionId,
                host.isBlank() || "in-flight-placeholder".equals(host) ? null : host,
                Set.of(callId));
        Loggers.AGENT.info(
                "[BARGE-PLACEHOLDER] callId={}, toolName={}, hostTaskId={}, "
                        + "T:toolCallId={},content=[mirrored-from-rust],rail=in_flight_t, "
                        + "A:[mirrored-from-rust],rail=in_flight_a",
                callId,
                tool,
                host.isBlank() ? "-" : host,
                callId);
    }
}
