/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;

/**
 * Session-scoped registry of remote tool calls dispatched but not yet completed.
 * <p>
 * Framework-internal registry. Application / demo product code must use
 * {@link com.openjiuwen.core.duplexagent.DuplexDelegationSession}.
 */
public final class InFlightDelegationRegistry {

    private InFlightDelegationRegistry() {
    }

    public static void register(Session session, InFlightDelegation delegation) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null || delegation == null) {
            return;
        }
        String sessionId = agentSession.getSessionId();
        InFlightDelegationLiveStore.upsert(sessionId, delegation);
        syncPersistedState(agentSession, sessionId);
    }

    public static InFlightDelegation get(Session session, String callId) {
        if (callId == null || callId.isBlank()) {
            return null;
        }
        String sessionId = resolveSessionId(session);
        if (sessionId != null) {
            InFlightDelegation live = InFlightDelegationLiveStore.get(sessionId, callId);
            if (live != null) {
                return live;
            }
            // Live index is membership-authoritative across parallel streams.
            if (InFlightDelegationLiveStore.isTracked(sessionId)) {
                return null;
            }
        }
        return loadPersistedMap(session).get(callId);
    }

    public static List<InFlightDelegation> listOpen(Session session) {
        return new ArrayList<>(mergedMap(session).values());
    }

    public static List<InFlightDelegation> listNeedingPlaceholder(Session session) {
        List<InFlightDelegation> result = new ArrayList<>();
        for (InFlightDelegation delegation : mergedMap(session).values()) {
            if (!delegation.isPlaceholderCommitted()) {
                result.add(delegation);
            }
        }
        return result;
    }

    /** Live dispatches still running for the given remote agent tool (excludes placeholder-only entries). */
    public static List<InFlightDelegation> listLiveOpenForAgent(Session session, String toolName) {
        if (toolName == null || toolName.isBlank()) {
            return List.of();
        }
        List<InFlightDelegation> result = new ArrayList<>();
        for (InFlightDelegation delegation : mergedMap(session).values()) {
            if (!isLiveDispatch(delegation)) {
                continue;
            }
            if (toolName.equalsIgnoreCase(delegation.getToolName())) {
                result.add(delegation);
            }
        }
        return result;
    }

    /**
     * Releases live in-flight tracking for a remote agent so a new same-DA dispatch is not
     * blocked by {@link InFlightDelegationToolCallFilter}. Does not cancel remote A2A tasks.
     */
    public static void abandonLiveForAgent(Session session, String toolName) {
        if (toolName == null || toolName.isBlank()) {
            return;
        }
        for (InFlightDelegation delegation : listLiveOpenForAgent(session, toolName)) {
            complete(session, delegation.getCallId());
        }
    }

    public static void markPlaceholderCommitted(Session session, String callId) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null || callId == null || callId.isBlank()) {
            return;
        }
        String sessionId = agentSession.getSessionId();
        InFlightDelegationLiveStore.markPlaceholderCommitted(sessionId, callId);
        InFlightDelegation existing = mergedMap(session).get(callId);
        if (existing != null) {
            InFlightDelegationLiveStore.upsert(sessionId, existing.withPlaceholderCommitted(true));
        }
        syncPersistedState(agentSession, sessionId);
    }

    public static void complete(Session session, String callId) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null || callId == null || callId.isBlank()) {
            return;
        }
        String sessionId = agentSession.getSessionId();
        InFlightDelegationLiveStore.remove(sessionId, callId);
        Map<String, InFlightDelegation> persisted = loadPersistedMap(agentSession);
        persisted.remove(callId);
        persist(agentSession, InFlightDelegationLiveStore.mergeInto(sessionId, persisted));
    }

    /**
     * Whether the same tool+query is already in-flight from a live dispatch
     * ({@link RemoteAgentDelegationRail#beforeToolCall}), not merely a dangling LLM
     * tool call that received a synthetic placeholder on a later user turn.
     */
    public static boolean hasOpenDuplicate(Session session, String toolName, String userQuery) {
        if (toolName == null || toolName.isBlank()) {
            return false;
        }
        String normalizedQuery = normalizeQuery(userQuery);
        for (InFlightDelegation delegation : mergedMap(session).values()) {
            if (!isLiveDispatch(delegation)) {
                continue;
            }
            if (!toolName.equalsIgnoreCase(delegation.getToolName())) {
                continue;
            }
            if (normalizedQuery == null || normalizedQuery.equals(normalizeQuery(delegation.getUserQuery()))) {
                return true;
            }
        }
        return false;
    }

    /** True when the delegation was registered at actual tool dispatch time. */
    static boolean isLiveDispatch(InFlightDelegation delegation) {
        if (delegation == null) {
            return false;
        }
        String hostTaskId = delegation.getHostTaskId();
        return hostTaskId != null
                && !hostTaskId.isBlank()
                && !"in-flight-placeholder".equals(hostTaskId);
    }

    public static boolean hadPlaceholder(Session session, String callId) {
        InFlightDelegation delegation = get(session, callId);
        return delegation != null && delegation.isPlaceholderCommitted();
    }

    /**
     * Clears the process-wide live index for a session (called when the host session completes).
     */
    public static void clearLiveSession(String sessionId) {
        InFlightDelegationLiveStore.clear(sessionId);
        SupersededHostTaskStore.clearSession(sessionId);
        InFlightCompletedToolStore.clearSession(sessionId);
    }

    private static Map<String, InFlightDelegation> mergedMap(Session session) {
        String sessionId = resolveSessionId(session);
        Map<String, InFlightDelegation> persisted = loadPersistedMap(session);
        if (sessionId == null) {
            return persisted;
        }
        return InFlightDelegationLiveStore.mergeInto(sessionId, persisted);
    }

    private static void syncPersistedState(AgentSessionApi agentSession, String sessionId) {
        persist(agentSession, InFlightDelegationLiveStore.mergeInto(sessionId, loadPersistedMap(agentSession)));
    }

    private static Map<String, InFlightDelegation> loadPersistedMap(Session session) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null) {
            return new LinkedHashMap<>();
        }
        Object raw = agentSession.getState(InFlightDelegationKeys.STATE_KEY);
        Map<String, InFlightDelegation> map = new LinkedHashMap<>();
        if (raw instanceof Map<?, ?> rawMap) {
            rawMap.forEach((key, value) -> {
                InFlightDelegation delegation = InFlightDelegation.fromMap(value);
                if (delegation != null) {
                    map.put(delegation.getCallId(), delegation);
                }
            });
            return map;
        }
        if (raw instanceof Iterable<?> iterable) {
            for (Object item : iterable) {
                InFlightDelegation delegation = InFlightDelegation.fromMap(item);
                if (delegation != null) {
                    map.put(delegation.getCallId(), delegation);
                }
            }
        }
        return map;
    }

    private static void persist(AgentSessionApi session, Map<String, InFlightDelegation> map) {
        if (map.isEmpty()) {
            Map<String, Object> cleared = new java.util.HashMap<>();
            cleared.put(InFlightDelegationKeys.STATE_KEY, null);
            session.updateState(cleared);
            return;
        }
        Map<String, Object> serialized = new LinkedHashMap<>();
        map.values().forEach(d -> serialized.put(d.getCallId(), d.toMap()));
        session.updateState(Map.of(InFlightDelegationKeys.STATE_KEY, serialized));
    }

    private static String resolveSessionId(Session session) {
        return session != null ? session.getSessionId() : null;
    }

    static String normalizeQuery(String query) {
        if (query == null) {
            return null;
        }
        String trimmed = query.trim();
        return trimmed.isEmpty() ? null : trimmed;
    }

    static boolean queriesEquivalent(String left, String right) {
        return Objects.equals(normalizeQuery(left), normalizeQuery(right));
    }

    private static AgentSessionApi asAgentSession(Session session) {
        return session instanceof AgentSessionApi agentSession ? agentSession : null;
    }

}
