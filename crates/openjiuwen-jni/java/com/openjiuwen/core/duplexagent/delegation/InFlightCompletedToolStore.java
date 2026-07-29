/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.foundation.llm.schema.ToolMessage;

import java.util.Collection;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Holds tool results that finished under UA-atomic staging (not yet in the shared
 * {@link com.openjiuwen.core.context.ModelContext}) so barge-in can close history with the
 * <em>real</em> T instead of a synthetic in-flight placeholder.
 * <p>
 * Also accumulates partial assistant stream text per host React task for the same window
 * (T ready / A still streaming).
 */
public final class InFlightCompletedToolStore {

    private static final ConcurrentHashMap<String, ConcurrentHashMap<String, ToolMessage>> TOOLS_BY_SESSION =
            new ConcurrentHashMap<>();
    private static final ConcurrentHashMap<String, ConcurrentHashMap<String, StringBuilder>> PARTIAL_A_BY_SESSION =
            new ConcurrentHashMap<>();

    private InFlightCompletedToolStore() {
    }

    public static void putTool(String sessionId, ToolMessage toolMessage) {
        if (sessionId == null || toolMessage == null || toolMessage.getToolCallId() == null
                || toolMessage.getToolCallId().isBlank()) {
            return;
        }
        TOOLS_BY_SESSION
                .computeIfAbsent(sessionId, ignored -> new ConcurrentHashMap<>())
                .put(toolMessage.getToolCallId(), toolMessage);
    }

    public static void putTools(String sessionId, Collection<ToolMessage> toolMessages) {
        if (sessionId == null || toolMessages == null || toolMessages.isEmpty()) {
            return;
        }
        for (ToolMessage toolMessage : toolMessages) {
            putTool(sessionId, toolMessage);
        }
    }

    public static ToolMessage getTool(String sessionId, String callId) {
        if (sessionId == null || callId == null || callId.isBlank()) {
            return null;
        }
        ConcurrentHashMap<String, ToolMessage> map = TOOLS_BY_SESSION.get(sessionId);
        return map != null ? map.get(callId) : null;
    }

    public static void removeTool(String sessionId, String callId) {
        if (sessionId == null || callId == null || callId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, ToolMessage> map = TOOLS_BY_SESSION.get(sessionId);
        if (map != null) {
            map.remove(callId);
        }
    }

    public static void appendPartialAssistant(String sessionId, String hostTaskId, String delta) {
        if (sessionId == null || hostTaskId == null || hostTaskId.isBlank()
                || delta == null || delta.isEmpty()) {
            return;
        }
        PARTIAL_A_BY_SESSION
                .computeIfAbsent(sessionId, ignored -> new ConcurrentHashMap<>())
                .computeIfAbsent(hostTaskId, ignored -> new StringBuilder())
                .append(delta);
    }

    public static String getPartialAssistant(String sessionId, String hostTaskId) {
        if (sessionId == null || hostTaskId == null || hostTaskId.isBlank()) {
            return "";
        }
        ConcurrentHashMap<String, StringBuilder> map = PARTIAL_A_BY_SESSION.get(sessionId);
        if (map == null) {
            return "";
        }
        StringBuilder builder = map.get(hostTaskId);
        return builder == null ? "" : builder.toString();
    }

    public static void clearHost(String sessionId, String hostTaskId) {
        if (sessionId == null || hostTaskId == null || hostTaskId.isBlank()) {
            return;
        }
        ConcurrentHashMap<String, StringBuilder> map = PARTIAL_A_BY_SESSION.get(sessionId);
        if (map != null) {
            map.remove(hostTaskId);
        }
    }

    public static void clearSession(String sessionId) {
        if (sessionId == null) {
            return;
        }
        TOOLS_BY_SESSION.remove(sessionId);
        PARTIAL_A_BY_SESSION.remove(sessionId);
    }
}
