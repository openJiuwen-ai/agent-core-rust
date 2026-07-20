/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Process-wide in-flight delegation index keyed by host session id.
 * <p>
 * Parallel session streams each hold their own {@link com.openjiuwen.core.session.AgentSessionApi}
 * instance; checkpoint deferral keeps per-stream global state isolated until postRun. This store
 * makes registry updates visible across concurrent streams for the same session id.
 */
final class InFlightDelegationLiveStore {

    private static final ConcurrentHashMap<String, ConcurrentHashMap<String, InFlightDelegation>> BY_SESSION =
            new ConcurrentHashMap<>();

    private InFlightDelegationLiveStore() {
    }

    static InFlightDelegation get(String sessionId, String callId) {
        if (sessionId == null || callId == null || callId.isBlank()) {
            return null;
        }
        ConcurrentHashMap<String, InFlightDelegation> map = BY_SESSION.get(sessionId);
        return map != null ? map.get(callId) : null;
    }

    static Map<String, InFlightDelegation> snapshot(String sessionId) {
        if (sessionId == null) {
            return Map.of();
        }
        ConcurrentHashMap<String, InFlightDelegation> map = BY_SESSION.get(sessionId);
        if (map == null || map.isEmpty()) {
            return Map.of();
        }
        return Map.copyOf(map);
    }

    static Map<String, InFlightDelegation> mergeInto(String sessionId, Map<String, InFlightDelegation> persisted) {
        Map<String, InFlightDelegation> merged = new LinkedHashMap<>();
        if (persisted != null) {
            merged.putAll(persisted);
        }
        if (sessionId == null) {
            return merged;
        }
        ConcurrentHashMap<String, InFlightDelegation> live = BY_SESSION.get(sessionId);
        if (live == null || live.isEmpty()) {
            return merged;
        }
        live.forEach((callId, liveDelegation) ->
                merged.merge(callId, liveDelegation, InFlightDelegationLiveStore::mergeDelegations));
        return merged;
    }

    static void upsert(String sessionId, InFlightDelegation delegation) {
        if (sessionId == null || delegation == null || delegation.getCallId() == null) {
            return;
        }
        BY_SESSION.computeIfAbsent(sessionId, ignored -> new ConcurrentHashMap<>())
                .merge(delegation.getCallId(), delegation, InFlightDelegationLiveStore::mergeDelegations);
    }

    static void markPlaceholderCommitted(String sessionId, String callId) {
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, InFlightDelegation> map = BY_SESSION.get(sessionId);
        if (map == null) {
            return;
        }
        map.computeIfPresent(callId, (ignored, existing) -> existing.withPlaceholderCommitted(true));
    }

    static void remove(String sessionId, String callId) {
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, InFlightDelegation> map = BY_SESSION.get(sessionId);
        if (map == null) {
            return;
        }
        map.remove(callId);
        if (map.isEmpty()) {
            BY_SESSION.remove(sessionId, map);
        }
    }

    static void clear(String sessionId) {
        if (sessionId != null) {
            BY_SESSION.remove(sessionId);
        }
    }

    private static InFlightDelegation mergeDelegations(InFlightDelegation left, InFlightDelegation right) {
        if (left == null) {
            return right;
        }
        if (right == null) {
            return left;
        }
        boolean placeholderCommitted = left.isPlaceholderCommitted() || right.isPlaceholderCommitted();
        return InFlightDelegation.builder()
                .callId(coalesce(right.getCallId(), left.getCallId()))
                .toolName(coalesce(right.getToolName(), left.getToolName()))
                .userQuery(coalesce(right.getUserQuery(), left.getUserQuery()))
                .hostTaskId(coalesce(right.getHostTaskId(), left.getHostTaskId()))
                .uaTurnSeq(right.getUaTurnSeq() >= 0 ? right.getUaTurnSeq() : left.getUaTurnSeq())
                .placeholderCommitted(placeholderCommitted)
                .startedAtMs(right.getStartedAtMs() > 0 ? right.getStartedAtMs() : left.getStartedAtMs())
                .build();
    }

    private static String coalesce(String preferred, String fallback) {
        if (preferred != null && !preferred.isBlank()) {
            return preferred;
        }
        return fallback;
    }
}
