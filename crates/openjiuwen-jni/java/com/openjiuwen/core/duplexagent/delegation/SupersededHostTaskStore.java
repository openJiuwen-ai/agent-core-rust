/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;

import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;

/**
 * Tracks React host tasks / tool call ids superseded when a newer user turn commits in-flight
 * placeholders. The interrupted host must stop writing to the shared session buffer; late tool
 * results still flow via background U* / forceFinish.
 */
public final class SupersededHostTaskStore {

    private static final ConcurrentHashMap<String, SessionSupersedeState> BY_SESSION =
            new ConcurrentHashMap<>();

    private SupersededHostTaskStore() {
    }

    public static void mark(
            Session session,
            String hostTaskId,
            Set<String> abandonedCallIds) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null) {
            return;
        }
        markMemoryOnly(sessionId, hostTaskId, abandonedCallIds);
        AgentSessionApi agentSession = session instanceof AgentSessionApi api ? api : null;
        if (agentSession != null) {
            SessionSupersedeState state = BY_SESSION.get(sessionId);
            if (state != null) {
                persist(agentSession, state);
            }
        }
    }

    /**
     * Update the process-wide supersede index without persisting to the Rust
     * session. Used by {@link JniBargeMirrorBridge} so placeholder mirror never
     * re-enters {@code nativeUpdateStateBySessionId} on the streamCb worker.
     */
    public static void markMemoryOnly(
            String sessionId,
            String hostTaskId,
            Set<String> abandonedCallIds) {
        if (sessionId == null || sessionId.isBlank()) {
            return;
        }
        SessionSupersedeState state = BY_SESSION.computeIfAbsent(sessionId, ignored -> new SessionSupersedeState());
        if (hostTaskId != null && !hostTaskId.isBlank()
                && !"in-flight-placeholder".equals(hostTaskId)) {
            state.hostTaskIds.add(hostTaskId);
        }
        if (abandonedCallIds != null) {
            for (String callId : abandonedCallIds) {
                if (callId != null && !callId.isBlank()) {
                    state.abandonedCallIds.add(callId);
                }
            }
        }
    }

    public static boolean isHostSuperseded(Session session, String hostTaskId) {
        if (hostTaskId == null || hostTaskId.isBlank()) {
            return false;
        }
        SessionSupersedeState state = stateOf(session);
        return state != null && state.hostTaskIds.contains(hostTaskId);
    }

    public static boolean isAbandonedCall(Session session, String callId) {
        if (callId == null || callId.isBlank()) {
            return false;
        }
        SessionSupersedeState state = stateOf(session);
        return state != null && state.abandonedCallIds.contains(callId);
    }

    public static Set<String> abandonedCallIds(Session session) {
        SessionSupersedeState state = stateOf(session);
        if (state == null || state.abandonedCallIds.isEmpty()) {
            return Set.of();
        }
        return Collections.unmodifiableSet(new LinkedHashSet<>(state.abandonedCallIds));
    }

    public static void clearSession(String sessionId) {
        if (sessionId != null) {
            BY_SESSION.remove(sessionId);
        }
    }

    private static SessionSupersedeState stateOf(Session session) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null) {
            return null;
        }
        SessionSupersedeState live = BY_SESSION.get(sessionId);
        if (live != null) {
            return live;
        }
        AgentSessionApi agentSession = session instanceof AgentSessionApi api ? api : null;
        if (agentSession == null) {
            return null;
        }
        SessionSupersedeState loaded = loadPersisted(agentSession);
        if (loaded != null) {
            BY_SESSION.put(sessionId, loaded);
        }
        return loaded;
    }

    private static void persist(AgentSessionApi session, SessionSupersedeState state) {
        Map<String, Object> payload = Map.of(
                "host_task_ids", Set.copyOf(state.hostTaskIds),
                "abandoned_call_ids", Set.copyOf(state.abandonedCallIds));
        session.updateState(Map.of(InFlightDelegationKeys.SUPERSEDED_HOST_STATE_KEY, payload));
    }

    @SuppressWarnings("unchecked")
    private static SessionSupersedeState loadPersisted(AgentSessionApi session) {
        Object raw = session.getState(InFlightDelegationKeys.SUPERSEDED_HOST_STATE_KEY);
        if (!(raw instanceof Map<?, ?> map)) {
            return null;
        }
        SessionSupersedeState state = new SessionSupersedeState();
        Object hosts = map.get("host_task_ids");
        if (hosts instanceof Iterable<?> iterable) {
            for (Object item : iterable) {
                if (item != null) {
                    state.hostTaskIds.add(String.valueOf(item));
                }
            }
        }
        Object calls = map.get("abandoned_call_ids");
        if (calls instanceof Iterable<?> iterable) {
            for (Object item : iterable) {
                if (item != null) {
                    state.abandonedCallIds.add(String.valueOf(item));
                }
            }
        }
        return state;
    }

    private static String resolveSessionId(Session session) {
        return session != null ? session.getSessionId() : null;
    }

    private static final class SessionSupersedeState {
        private final Set<String> hostTaskIds = ConcurrentHashMap.newKeySet();
        private final Set<String> abandonedCallIds = ConcurrentHashMap.newKeySet();
    }
}
