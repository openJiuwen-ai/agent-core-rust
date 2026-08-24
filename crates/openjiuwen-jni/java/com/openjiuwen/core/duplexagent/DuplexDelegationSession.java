/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSinkSource;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationEventPublisher;
import com.openjiuwen.core.duplexagent.delegation.InFlightDelegation;
import com.openjiuwen.core.duplexagent.delegation.InFlightDelegationRegistry;
import com.openjiuwen.core.duplexagent.delegation.PendingRemoteDelegation;
import com.openjiuwen.core.duplexagent.delegation.PendingRemoteDelegationStore;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationHandoff;
import com.openjiuwen.core.duplexagent.schema.GatedToolCall;
import com.openjiuwen.core.duplexagent.schema.GatedToolCallRegistry;
import com.openjiuwen.core.duplexagent.schema.GatedToolCallStatus;
import com.openjiuwen.core.duplexagent.schema.MessageStamper;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteView;
import com.openjiuwen.core.runner.Runner;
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

    /** Map key for sticky remote base URL on A2A / tool results. */
    public static final String REMOTE_BASE_URL = PendingRemoteDelegationKeys.REMOTE_BASE_URL;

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

    /** True when {@code sessionId} is a DA child conversation ({@code …:delegate:…}). */
    public static boolean isDelegateSessionId(String sessionId) {
        return sessionId != null && sessionId.contains(PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX);
    }

    // --- gated tool park (DA gate rail) ---

    /**
     * Park a planned toolCall until SA approves MCP. Prefer this over
     * {@link GatedToolCallRegistry} / {@link GatedToolCall}.
     */
    public static void parkGatedTool(
            Session session,
            String callId,
            String toolName,
            String argumentsJson,
            String hostTaskId,
            String originalUserQuery) {
        GatedToolCallRegistry.park(session, GatedToolCall.builder()
                .callId(callId)
                .toolName(toolName)
                .argumentsJson(argumentsJson != null ? argumentsJson : "{}")
                .hostTaskId(hostTaskId)
                .originalUserQuery(originalUserQuery != null ? originalUserQuery : "")
                .status(GatedToolCallStatus.WAITING)
                .build());
    }

    /** Host task id stamped on the assistant message, or null. */
    public static String hostTaskRefFromMetadata(Map<String, Object> assistantMetadata) {
        if (assistantMetadata == null) {
            return null;
        }
        Object ref = assistantMetadata.get(MessageStamper.TASK_REF_KEY);
        if (ref == null || String.valueOf(ref).isBlank()) {
            return null;
        }
        return String.valueOf(ref);
    }

    // --- live in-flight (cross-DA gate) ---

    public static boolean hasLiveOpen(Session session, String agentId) {
        return !InFlightDelegationRegistry.listLiveOpenForAgent(session, agentId).isEmpty();
    }

    /**
     * Test / fixture helper: register a live open in-flight row. Product rails should only
     * query via {@link #hasLiveOpen} / {@link #otherLiveRemoteAgentIds}.
     */
    public static void registerLiveOpenForTests(
            Session session,
            String callId,
            String toolName,
            String userQuery,
            String hostTaskId,
            int uaTurnSeq) {
        InFlightDelegationRegistry.register(session, InFlightDelegation.builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(userQuery)
                .hostTaskId(hostTaskId)
                .uaTurnSeq(uaTurnSeq)
                .build());
    }

    /** Test helper: clear live in-flight rows for a session. */
    public static void clearLiveOpenForTests(String sessionId) {
        InFlightDelegationRegistry.clearLiveSession(sessionId);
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

    /**
     * Best-effort lookup of the host SA MCP async result sink (for sticky UI publish).
     */
    public static McpAsyncTaskResultSink resolveMcpAsyncResultSink() {
        try {
            Object sa = Runner.resourceMgr().getAgent("system-agent");
            if (sa instanceof DuplexHostAgent host
                    && host.getAbilityManager() instanceof McpAsyncTaskResultSinkSource source) {
                return source.getMcpAsyncTaskResultSink();
            }
        } catch (RuntimeException ignored) {
            // best-effort
        }
        return null;
    }

    /**
     * Best-effort lookup of the host agent's MCP async result sink (for sticky UI publish).
     *
     * @param hostAgentId resource-mgr agent id of the duplex host (e.g. demo {@code system-agent})
     */
    public static McpAsyncTaskResultSink resolveMcpAsyncResultSink(String hostAgentId) {
        if (hostAgentId == null || hostAgentId.isBlank()) {
            return null;
        }
        if ("system-agent".equals(hostAgentId)) {
            return resolveMcpAsyncResultSink();
        }
        try {
            Object hostAgent = Runner.resourceMgr().getAgent(hostAgentId);
            if (hostAgent instanceof DuplexHostAgent host
                    && host.getAbilityManager() instanceof McpAsyncTaskResultSinkSource source) {
                return source.getMcpAsyncTaskResultSink();
            }
        } catch (RuntimeException ignored) {
            // best-effort
        }
        return null;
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
