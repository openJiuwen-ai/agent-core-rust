/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniGatedBargeCancel;

import java.util.ArrayList;
import java.util.List;

/**
 * Session-scoped park of toolCalls that must keep the same callId until SA approves MCP.
 *
 * <p>Thin shell: behaviour (the process-wide registry) lives in the Rust core via
 * {@link JniGatedBargeCancel}; this class only marshals data across the boundary.
 */
public final class GatedToolCallRegistry {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private GatedToolCallRegistry() {
    }

    /** Park a planned toolCall (WAITING). MCP must not run until {@link #approve}. */
    public static void park(Session session, GatedToolCall gated) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || gated == null || gated.getCallId() == null || gated.getCallId().isBlank()) {
            return;
        }
        JniGatedBargeCancel.nativeGatedPark(sessionId, toJson(gated));
    }

    /** SA go: allow MCP for this callId; still protected from placeholder until {@link #complete}. */
    public static void approve(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        JniGatedBargeCancel.nativeGatedApprove(sessionId, callId);
    }

    /**
     * Foreground await timed out: ReactLoop may continue; callId stays resumable for SA sticky approve.
     */
    public static void markBackground(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        JniGatedBargeCancel.nativeGatedMarkBackground(sessionId, callId);
    }

    /** After real ToolMessage is written for callId (or gate cancelled). */
    public static void complete(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        JniGatedBargeCancel.nativeGatedComplete(sessionId, callId);
    }

    public static GatedToolCall get(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return null;
        }
        return fromJson(JniGatedBargeCancel.nativeGatedGet(sessionId, callId));
    }

    /** WAITING or APPROVED — must not receive synthetic placeholder T. */
    public static boolean isGated(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return false;
        }
        return JniGatedBargeCancel.nativeGatedIsGated(sessionId, callId);
    }

    public static boolean isWaiting(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return false;
        }
        return JniGatedBargeCancel.nativeGatedIsWaiting(sessionId, callId);
    }

    public static boolean isApproved(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return false;
        }
        return JniGatedBargeCancel.nativeGatedIsApproved(sessionId, callId);
    }

    /** True when MCP may execute this callId under the gate protocol. */
    public static boolean mayExecute(Session session, String callId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || callId == null || callId.isBlank()) {
            return true;
        }
        return JniGatedBargeCancel.nativeGatedMayExecute(sessionId, callId);
    }

    public static List<GatedToolCall> list(Session session) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null) {
            return List.of();
        }
        return fromJsonArray(JniGatedBargeCancel.nativeGatedListResumable(sessionId));
    }

    public static boolean hasWaitingForHost(Session session, String hostTaskId) {
        return !listWaitingForHost(session, hostTaskId).isEmpty();
    }

    public static List<GatedToolCall> listWaitingForHost(Session session, String hostTaskId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || hostTaskId == null || hostTaskId.isBlank()) {
            return List.of();
        }
        return fromJsonArray(JniGatedBargeCancel.nativeGatedListWaitingForHost(sessionId, hostTaskId));
    }

    public static List<GatedToolCall> listApprovedForHost(Session session, String hostTaskId) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null || hostTaskId == null || hostTaskId.isBlank()) {
            return List.of();
        }
        return fromJsonArray(JniGatedBargeCancel.nativeGatedListApprovedForHost(sessionId, hostTaskId));
    }

    public static List<GatedToolCall> listResumable(Session session) {
        String sessionId = resolveSessionId(session);
        if (sessionId == null) {
            return List.of();
        }
        return fromJsonArray(JniGatedBargeCancel.nativeGatedListResumable(sessionId));
    }

    public static List<GatedToolCall> listResumableBySessionId(String sessionId) {
        if (sessionId == null || sessionId.isBlank()) {
            return List.of();
        }
        return fromJsonArray(JniGatedBargeCancel.nativeGatedListResumable(sessionId));
    }

    public static void clearSession(String sessionId) {
        if (sessionId != null) {
            JniGatedBargeCancel.nativeGatedClearSession(sessionId);
        }
    }

    /** Drop one parked row by session id (used when closing DA parks from the host barge path). */
    public static void completeBySessionId(String sessionId, String callId) {
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        JniGatedBargeCancel.nativeGatedComplete(sessionId, callId);
    }

    private static GatedToolCall fromJson(String json) {
        if (json == null || json.isBlank() || "null".equals(json)) {
            return null;
        }
        try {
            return MAPPER.readValue(json, GatedToolCall.class);
        } catch (Exception e) {
            return null;
        }
    }

    private static List<GatedToolCall> fromJsonArray(String json) {
        try {
            if (json == null || json.isBlank()) {
                return List.of();
            }
            var array = MAPPER.readTree(json);
            if (!array.isArray()) {
                return List.of();
            }
            List<GatedToolCall> out = new ArrayList<>();
            for (var node : array) {
                out.add(MAPPER.treeToValue(node, GatedToolCall.class));
            }
            return out;
        } catch (Exception e) {
            return List.of();
        }
    }

    private static String toJson(GatedToolCall gated) {
        try {
            return MAPPER.writeValueAsString(gated);
        } catch (Exception e) {
            return "{}";
        }
    }

    private static String resolveSessionId(Session session) {
        if (session == null) {
            return null;
        }
        return session.getSessionId();
    }
}
