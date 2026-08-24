/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.JniModelContext;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.context.SessionLockedModelContext;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.jni.JniGatedBargeCancel;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Public facade for gated barge-cancel: SPI ({@link Handler}), cancel T*A* formatting
 * ({@link CancelTaFormatter}), and static helpers to close parked toolCalls on SA/DA buffers.
 *
 * <p>Thin shell: behaviour (registry + commit) lives in the Rust core via
 * {@link JniGatedBargeCancel}. Demo should import only this class; use nested
 * {@link Side} / {@link CancelTaFormatter} / {@link Handler} without separate
 * top-level imports.
 */
public final class GatedToolBargeCancelSupport {

    private static final String GATED_CANCEL_METADATA_KEY = "gated_cancel";

    private GatedToolBargeCancelSupport() {
    }

    /** Which session buffer receives gated-cancel synthetic T*A* (SA host vs DA child). */
    public enum Side {
        HOST,
        DELEGATE;

        public static Side fromLegacy(GatedCancelSide side) {
            if (side == GatedCancelSide.DELEGATE) {
                return DELEGATE;
            }
            return HOST;
        }

        public GatedCancelSide toLegacy() {
            return this == DELEGATE ? GatedCancelSide.DELEGATE : GatedCancelSide.HOST;
        }
    }

    /**
     * SPI for synthetic T*A* when a barge cancels a stale gated / sticky park.
     */
    @FunctionalInterface
    public interface CancelTaFormatter {

        CancelTaFormatter DEFAULT = (toolName, parkedUserQuery, side) -> {
            String json = JniGatedBargeCancel.nativeGatedDefaultCancelText(
                    toolName, parkedUserQuery, side == Side.DELEGATE);
            return parseTa(json);
        };

        SyntheticTaContent format(String toolName, String parkedUserQuery, Side side);
    }

    /**
     * Demo implements and registers on {@link com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig}.
     */
    public interface Handler {

        /**
         * @return true when a stale gated park was cancelled / closed
         */
        boolean onNewUserTurn(
                ContextEngine contextEngine,
                AgentSessionApi hostSession,
                String newUserQuery);

        /** Override for custom cancel T*A* copy; default matches extension legacy text. */
        default CancelTaFormatter cancelTaFormatter() {
            return CancelTaFormatter.DEFAULT;
        }
    }

    /** Planned toolCall row when registry is empty (demo sticky fallback). */
    public record ExplicitCancelCall(String callId, String toolName, String hostTaskId) {
    }

    public static boolean hasToolResponse(ModelContext modelContext, String callId) {
        if (modelContext == null || callId == null || callId.isBlank()) {
            return false;
        }
        String handle = contextHandle(modelContext);
        return handle != null && JniGatedBargeCancel.nativeGatedHasToolResponse(handle, callId);
    }

    public static boolean closeSingleCall(
            ModelContext modelContext,
            String sessionId,
            String callId,
            String toolName,
            String hostTaskId,
            String parkedUserQuery,
            Side side,
            CancelTaFormatter formatter) {
        return closeCallWithCancelMock(
                modelContext,
                sessionId,
                callId,
                toolName,
                hostTaskId,
                parkedUserQuery,
                side,
                formatter);
    }

    /**
     * Close every resumable gated toolCall for {@code sessionId} (DA child conversation).
     *
     * @return count of synthetic T*A* pairs written
     */
    public static int closeAllResumableCalls(
            ModelContext modelContext,
            String sessionId,
            String defaultParkedUserQuery,
            Side side,
            CancelTaFormatter formatter) {
        if (sessionId == null || sessionId.isBlank()) {
            return 0;
        }
        List<GatedToolCall> resumable = GatedToolCallRegistry.listResumableBySessionId(sessionId);
        if (resumable.isEmpty()) {
            return 0;
        }
        String handle = contextHandle(modelContext);
        if (handle == null) {
            return 0;
        }
        int closed = 0;
        for (GatedToolCall gated : resumable) {
            if (gated == null || gated.getCallId() == null || gated.getCallId().isBlank()) {
                continue;
            }
            String parked = firstNonBlank(gated.getOriginalUserQuery(), defaultParkedUserQuery);
            if (closeCallWithCancelMock(
                    modelContext,
                    sessionId,
                    gated.getCallId(),
                    gated.getToolName(),
                    gated.getHostTaskId(),
                    parked,
                    side,
                    formatter)) {
                closed++;
            }
        }
        return closed;
    }

    /**
     * Close explicit planned calls when registry has no resumable rows (demo fallback).
     *
     * @return count of synthetic T*A* pairs written
     */
    public static int closeExplicitCalls(
            ModelContext modelContext,
            String sessionId,
            List<ExplicitCancelCall> calls,
            String parkedUserQuery,
            Side side,
            CancelTaFormatter formatter) {
        if (calls == null || calls.isEmpty()) {
            return 0;
        }
        int closed = 0;
        for (ExplicitCancelCall call : calls) {
            if (call == null || call.callId() == null || call.callId().isBlank()) {
                continue;
            }
            if (closeCallWithCancelMock(
                    modelContext,
                    sessionId,
                    call.callId(),
                    call.toolName(),
                    call.hostTaskId(),
                    parkedUserQuery,
                    side,
                    formatter)) {
                closed++;
            }
        }
        return closed;
    }

    /**
     * Wrap legacy hook + formatter as a single {@link Handler} (extension builder compat).
     */
    public static Handler handlerFromLegacy(
            BargeGatedCancelHook hook,
            GatedToolCancelTaFormatter legacyFormatter) {
        if (hook == null) {
            return null;
        }
        GatedToolCancelTaFormatter resolvedFormatter =
                legacyFormatter != null ? legacyFormatter : GatedToolCancelTaFormatter.DEFAULT;
        CancelTaFormatter nestedFormatter = (toolName, parkedUserQuery, side) ->
                toSynthetic(resolvedFormatter.format(toolName, parkedUserQuery, side.toLegacy()));
        return new Handler() {
            @Override
            public boolean onNewUserTurn(
                    ContextEngine contextEngine,
                    AgentSessionApi hostSession,
                    String newUserQuery) {
                return hook.onNewUserTurn(
                        contextEngine, hostSession, newUserQuery, resolvedFormatter);
            }

            @Override
            public CancelTaFormatter cancelTaFormatter() {
                return nestedFormatter;
            }
        };
    }

    /**
     * Commit cancel T*A* when this callId has no ToolMessage yet; always
     * {@link GatedToolCallRegistry#complete} when {@code sessionId} + callId are valid.
     *
     * @return true when a synthetic T*A* pair was written
     */
    public static boolean closeCallWithCancelMock(
            ModelContext modelContext,
            String sessionId,
            String callId,
            String toolName,
            String hostTaskId,
            String parkedUserQuery,
            Side side,
            CancelTaFormatter formatter) {
        boolean wrote = false;
        String handle = contextHandle(modelContext);
        if (handle != null
                && callId != null
                && !callId.isBlank()
                && !hasToolResponse(modelContext, callId)) {
            CancelTaFormatter resolved = formatter != null ? formatter : CancelTaFormatter.DEFAULT;
            SyntheticTaContent content = resolved.format(toolName, parkedUserQuery, side);
            wrote = JniGatedBargeCancel.nativeGatedCloseCallWithCancelMock(
                    handle,
                    sessionId,
                    callId,
                    toolName,
                    hostTaskId,
                    parkedUserQuery,
                    side == Side.DELEGATE,
                    content.toolMessageContent(),
                    content.assistantMessageContent());
        }
        if (sessionId != null && callId != null && !callId.isBlank()) {
            GatedToolCallRegistry.completeBySessionId(sessionId, callId);
        }
        return wrote;
    }

    public static List<ExplicitCancelCall> explicitCallsFromMaps(List<Map<String, Object>> planned) {
        if (planned == null || planned.isEmpty()) {
            return List.of();
        }
        List<ExplicitCancelCall> out = new ArrayList<>();
        for (Map<String, Object> row : planned) {
            if (row == null) {
                continue;
            }
            String callId = stringOrNull(row.get("id"));
            if (callId == null) {
                continue;
            }
            out.add(new ExplicitCancelCall(
                    callId,
                    stringOrNull(row.get("name")),
                    stringOrNull(row.get("hostTaskId"))));
        }
        return out;
    }

    private static SyntheticTaContent parseTa(String json) {
        if (json == null || json.isBlank()) {
            return new SyntheticTaContent("", "");
        }
        try {
            var node = com.fasterxml.jackson.databind.json.JsonMapper.builder().build().readTree(json);
            String t = node.path("t").asText("");
            String a = node.path("a").asText("");
            return new SyntheticTaContent(t, a);
        } catch (Exception e) {
            return new SyntheticTaContent("", "");
        }
    }

    private static String contextHandle(ModelContext modelContext) {
        ModelContext current = modelContext;
        while (current instanceof SessionLockedModelContext locked) {
            current = locked.unwrap();
        }
        if (current instanceof JniModelContext jni) {
            return jni.getContextHandle();
        }
        return null;
    }

    private static SyntheticTaContent toSynthetic(SyntheticTaContent content) {
        return content != null ? content : new SyntheticTaContent("", "");
    }

    private static String firstNonBlank(String a, String b) {
        if (a != null && !a.isBlank()) {
            return a.trim();
        }
        if (b != null && !b.isBlank()) {
            return b.trim();
        }
        return a != null ? a : b;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
    }
}
