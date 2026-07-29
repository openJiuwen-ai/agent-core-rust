/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationEventPublisher;
import com.openjiuwen.core.duplexagent.delegation.InFlightDelegation;
import com.openjiuwen.core.duplexagent.delegation.InFlightDelegationRegistry;
import com.openjiuwen.core.duplexagent.delegation.PendingRemoteDelegation;
import com.openjiuwen.core.duplexagent.delegation.PendingRemoteDelegationStore;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationHandoff;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteView;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Public session API for pending remote delegation, live in-flight visibility, and
 * background-completion publish / handoff helpers.
 * <p>
 * Application code should use this (and {@link PendingRemoteView}) instead of the persistence
 * DTOs / stores under {@code duplexagent.delegation}.
 */
public final class DuplexDelegationSession {

    private DuplexDelegationSession() {
    }

    // --- pending remote (input_required / gated park sticky) ---

    public static PendingRemoteView pending(Session session) {
        return toView(PendingRemoteDelegationStore.get(session));
    }

    public static boolean hasPending(Session session, String agentId) {
        return PendingRemoteDelegationStore.hasPendingForAgent(session, agentId);
    }

    /**
     * Create or replace the pending remote row. Callers merge fields themselves when updating
     * (read via {@link #pending}, then pass the desired snapshot).
     */
    public static void upsertPending(
            Session session,
            String remoteAgentId,
            String childConversationId,
            String a2aTaskId,
            String mcpTaskId,
            String pendingPrompt,
            String remoteBaseUrl,
            boolean asyncMcpInFlight) {
        if (remoteAgentId == null || remoteAgentId.isBlank()) {
            return;
        }
        PendingRemoteDelegationStore.save(
                session,
                PendingRemoteDelegation.builder()
                        .remoteAgentId(remoteAgentId)
                        .childConversationId(childConversationId)
                        .a2aTaskId(a2aTaskId)
                        .mcpTaskId(mcpTaskId)
                        .pendingPrompt(pendingPrompt)
                        .remoteBaseUrl(remoteBaseUrl)
                        .asyncMcpInFlight(asyncMcpInFlight)
                        .build());
    }

    public static void clearPending(Session session) {
        PendingRemoteDelegationStore.clear(session);
    }

    public static String childConversationId(String hostSessionId, String agentId) {
        return PendingRemoteDelegation.buildChildConversationId(hostSessionId, agentId);
    }

    // --- live in-flight (cross-DA gate) ---

    public static boolean hasLiveOpen(Session session, String agentId) {
        return !InFlightDelegationRegistry.listLiveOpenForAgent(session, agentId).isEmpty();
    }

    /**
     * Other live {@code *-agent} tool names still open on the session (excludes
     * {@code excludeAgentId} and placeholder-only rows).
     */
    public static List<String> otherLiveRemoteAgentIds(Session session, String excludeAgentId) {
        List<String> others = new ArrayList<>();
        for (InFlightDelegation delegation : InFlightDelegationRegistry.listOpen(session)) {
            String hostTaskId = delegation.getHostTaskId();
            if (hostTaskId == null
                    || hostTaskId.isBlank()
                    || "in-flight-placeholder".equals(hostTaskId)) {
                continue;
            }
            String agentId = delegation.getToolName();
            if (agentId == null || !agentId.endsWith("-agent")) {
                continue;
            }
            if (excludeAgentId != null && excludeAgentId.equalsIgnoreCase(agentId)) {
                continue;
            }
            boolean seen = false;
            for (String existing : others) {
                if (existing.equalsIgnoreCase(agentId)) {
                    seen = true;
                    break;
                }
            }
            if (!seen) {
                others.add(agentId);
            }
        }
        return others;
    }

    // --- background completion / DA handoff ---

    public static void publishBackgroundCompletion(
            Object agent,
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        BackgroundDelegationEventPublisher.publish(agent, session, payload);
    }

    /** Same map as {@link BackgroundDelegationHandoff#forceFinishResult()}. */
    public static Map<String, Object> handoffForceFinishResult() {
        return BackgroundDelegationHandoff.forceFinishResult();
    }

    private static PendingRemoteView toView(PendingRemoteDelegation delegation) {
        if (delegation == null) {
            return null;
        }
        return new PendingRemoteView(
                delegation.getRemoteAgentId(),
                delegation.getChildConversationId(),
                delegation.getRemoteBaseUrl(),
                delegation.getA2aTaskId(),
                delegation.getMcpTaskId(),
                delegation.getPendingPrompt(),
                delegation.isAsyncMcpInFlight());
    }
}
