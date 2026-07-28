/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.session.Session;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Session-scoped park of toolCalls that must keep the same callId until SA approves MCP.
 * <p>
 * Parked entries are excluded from {@link InFlightPlaceholderService} synthetic T/A and from
 * barge-in supersede/abandon so a later approve can execute the original callId.
 */
public final class GatedToolCallRegistry {

    private static final ConcurrentHashMap<String, ConcurrentHashMap<String, GatedToolCall>> BY_SESSION =
            new ConcurrentHashMap<>();

    private GatedToolCallRegistry() {
    }

    /** Park a planned toolCall (WAITING). MCP must not run until {@link #approve}. */
    public static void park(Session session, GatedToolCall gated) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || gated == null || gated.getCallId() == null || gated.getCallId().isBlank()) {
            return;
        }
        GatedToolCall toStore = gated.getStatus() == null
                ? gated.withStatus(GatedToolCallStatus.WAITING)
                : gated;
        if (toStore.getStatus() != GatedToolCallStatus.WAITING
                && toStore.getStatus() != GatedToolCallStatus.APPROVED) {
            toStore = toStore.withStatus(GatedToolCallStatus.WAITING);
        }
        BY_SESSION.computeIfAbsent(sessionId, ignored -> new ConcurrentHashMap<>())
                .put(toStore.getCallId(), toStore);
    }

    /** SA go: allow MCP for this callId; still protected from placeholder until {@link #complete}. */
    public static void approve(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, GatedToolCall> map = BY_SESSION.get(sessionId);
        if (map == null) {
            return;
        }
        map.computeIfPresent(callId, (ignored, existing) -> existing.withStatus(GatedToolCallStatus.APPROVED));
    }

    /**
     * Foreground await timed out: ReactLoop may continue; callId stays resumable for SA sticky approve.
     */
    public static void markBackground(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, GatedToolCall> map = BY_SESSION.get(sessionId);
        if (map == null) {
            return;
        }
        map.computeIfPresent(callId, (ignored, existing) -> {
            if (existing.isApproved()) {
                return existing;
            }
            return existing.withStatus(GatedToolCallStatus.BACKGROUND);
        });
    }

    /** After real ToolMessage is written for callId (or gate cancelled). */
    public static void complete(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, GatedToolCall> map = BY_SESSION.get(sessionId);
        if (map != null) {
            map.remove(callId);
            if (map.isEmpty()) {
                BY_SESSION.remove(sessionId, map);
            }
        }
    }

    public static GatedToolCall get(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return null;
        }
        ConcurrentHashMap<String, GatedToolCall> map = BY_SESSION.get(sessionId);
        return map != null ? map.get(callId) : null;
    }

    /** WAITING or APPROVED — must not receive synthetic placeholder T. */
    public static boolean isGated(Session session, String callId) {
        return get(session, callId) != null;
    }

    public static boolean isWaiting(Session session, String callId) {
        GatedToolCall gated = get(session, callId);
        return gated != null && gated.isWaiting();
    }

    public static boolean isApproved(Session session, String callId) {
        GatedToolCall gated = get(session, callId);
        return gated != null && gated.isApproved();
    }

    /** True when MCP may execute this callId under the gate protocol. */
    public static boolean mayExecute(Session session, String callId) {
        GatedToolCall gated = get(session, callId);
        if (gated == null) {
            return true;
        }
        return gated.isApproved();
    }

    public static List<GatedToolCall> list(Session session) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null) {
            return List.of();
        }
        ConcurrentHashMap<String, GatedToolCall> map = BY_SESSION.get(sessionId);
        if (map == null || map.isEmpty()) {
            return List.of();
        }
        return new ArrayList<>(map.values());
    }

    public static boolean hasWaitingForHost(Session session, String hostTaskId) {
        return !listWaitingForHost(session, hostTaskId).isEmpty();
    }

    public static List<GatedToolCall> listWaitingForHost(Session session, String hostTaskId) {
        List<GatedToolCall> out = new ArrayList<>();
        if (hostTaskId == null || hostTaskId.isBlank()) {
            return out;
        }
        for (GatedToolCall gated : list(session)) {
            if (gated != null && gated.isWaiting() && hostTaskId.equals(gated.getHostTaskId())) {
                out.add(gated);
            }
        }
        return out;
    }

    public static List<GatedToolCall> listApprovedForHost(Session session, String hostTaskId) {
        List<GatedToolCall> out = new ArrayList<>();
        if (hostTaskId == null || hostTaskId.isBlank()) {
            return out;
        }
        for (GatedToolCall gated : list(session)) {
            if (gated != null && gated.isApproved() && hostTaskId.equals(gated.getHostTaskId())) {
                out.add(gated);
            }
        }
        return out;
    }

    public static List<GatedToolCall> listResumable(Session session) {
        List<GatedToolCall> out = new ArrayList<>();
        for (GatedToolCall gated : list(session)) {
            if (gated != null && gated.isResumable()) {
                out.add(gated);
            }
        }
        return out;
    }

    public static void clearSession(String sessionId) {
        if (sessionId != null) {
            BY_SESSION.remove(sessionId);
        }
    }

    private static String resolveSessionId(Session session) {
        if (session == null) {
            return null;
        }
        return session.getSessionId();
    }
}
