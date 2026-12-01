/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.JniModelContext;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.jni.JniGatedBargeCancel;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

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
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private GatedToolBargeCancelSupport() {
    }

    /** Which session buffer receives gated-cancel synthetic T*A* (SA host vs DA child). */
    public enum Side {
        HOST,
        DELEGATE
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

    /** Lightweight resumable row parsed from the rust registry JSON (snake_case). */
    private record ResumableRow(String callId, String toolName, String hostTaskId, String originalUserQuery) {
    }

    public static boolean hasToolResponse(ModelContext modelContext, String callId) {
        if (modelContext == null || callId == null || callId.isBlank()) {
            return false;
        }
        String handle = contextHandle(modelContext);
        return handle != null && JniGatedBargeCancel.nativeGatedHasToolResponse(handle, callId);
    }

    /** 一次"取消 mock"关闭所需的全部入参。 */
    public record CancelMockRequest(ModelContext modelContext, String sessionId, String callId,
            String toolName, String hostTaskId, String parkedUserQuery, Side side,
            CancelTaFormatter formatter) {
    }

    public static boolean closeSingleCall(CancelMockRequest request) {
        return closeCallWithCancelMock(request);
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
        List<ResumableRow> resumable = listResumableRows(sessionId);
        int closed = 0;
        if (!resumable.isEmpty() && contextHandle(modelContext) != null) {
            for (ResumableRow gated : resumable) {
                if (gated == null || gated.callId() == null || gated.callId().isBlank()) {
                    continue;
                }
                String parked = firstNonBlank(gated.originalUserQuery(), defaultParkedUserQuery);
                if (closeCallWithCancelMock(new CancelMockRequest(
                        modelContext, sessionId, gated.callId(), gated.toolName(),
                        gated.hostTaskId(), parked, side, formatter))) {
                    closed++;
                }
            }
        }
        return closed;
    }

    /**
     * Close explicit planned calls when registry has no resumable rows (demo fallback).
     *
     * @return count of synthetic T*A* pairs written
     */
    /** 批量关闭显式取消调用所需的入参。 */
    public record ExplicitCloseRequest(ModelContext modelContext, String sessionId,
            List<ExplicitCancelCall> calls, String parkedUserQuery, Side side,
            CancelTaFormatter formatter) {
    }

    public static int closeExplicitCalls(ExplicitCloseRequest request) {
        ModelContext modelContext = request.modelContext();
        String sessionId = request.sessionId();
        List<ExplicitCancelCall> calls = request.calls();
        String parkedUserQuery = request.parkedUserQuery();
        Side side = request.side();
        CancelTaFormatter formatter = request.formatter();
        if (calls == null || calls.isEmpty()) {
            return 0;
        }
        int closed = 0;
        for (ExplicitCancelCall call : calls) {
            if (call == null || call.callId() == null || call.callId().isBlank()) {
                continue;
            }
            if (closeCallWithCancelMock(new CancelMockRequest(
                    modelContext, sessionId, call.callId(), call.toolName(),
                    call.hostTaskId(), parkedUserQuery, side, formatter))) {
                closed++;
            }
        }
        return closed;
    }

    /**
     * Commit cancel T*A* when this callId has no ToolMessage yet; always completes the
     * rust gated row when {@code sessionId} + callId are valid.
     *
     * @return true when a synthetic T*A* pair was written
     */
    public static boolean closeCallWithCancelMock(CancelMockRequest request) {
        ModelContext modelContext = request.modelContext();
        String sessionId = request.sessionId();
        String callId = request.callId();
        String toolName = request.toolName();
        String hostTaskId = request.hostTaskId();
        String parkedUserQuery = request.parkedUserQuery();
        Side side = request.side();
        CancelTaFormatter formatter = request.formatter();
        boolean wrote = false;
        String handle = contextHandle(modelContext);
        if (handle != null
                && callId != null
                && !callId.isBlank()
                && !hasToolResponse(modelContext, callId)) {
            CancelTaFormatter resolved = formatter != null ? formatter : CancelTaFormatter.DEFAULT;
            SyntheticTaContent content = resolved.format(toolName, parkedUserQuery, side);
            wrote = JniGatedBargeCancel.nativeGatedCloseCallWithCancelMock(new Object[] {
                    handle,
                    sessionId,
                    callId,
                    toolName,
                    hostTaskId,
                    parkedUserQuery,
                    side == Side.DELEGATE,
                    content.toolMessageContent(),
                    content.assistantMessageContent()});
        }
        if (sessionId != null && callId != null && !callId.isBlank()) {
            JniGatedBargeCancel.nativeGatedComplete(sessionId, callId);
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

    private static List<ResumableRow> listResumableRows(String sessionId) {
        String json = JniGatedBargeCancel.nativeGatedListResumable(sessionId);
        if (json == null || json.isBlank()) {
            return List.of();
        }
        try {
            return parseResumableRows(MAPPER.readTree(json));
        } catch (JsonProcessingException e) {
            return List.of();
        }
    }

    /**
     * 把 rust 注册表 JSON 数组解析为可恢复行列表，非对象或空 callId 的行跳过。
     *
     * @param array rust 注册表 JSON 数组节点
     * @return 可恢复行列表；非数组时为空列表
     */
    private static List<ResumableRow> parseResumableRows(JsonNode array) {
        if (array == null || !array.isArray()) {
            return List.of();
        }
        List<ResumableRow> out = new ArrayList<>();
        for (JsonNode node : array) {
            if (node == null || !node.isObject()) {
                continue;
            }
            String callId = textOrEmpty(node.get("call_id"));
            if (callId.isBlank()) {
                continue;
            }
            out.add(new ResumableRow(
                    callId,
                    textOrEmpty(node.get("tool_name")),
                    textOrEmpty(node.get("host_task_id")),
                    textOrEmpty(node.get("original_user_query"))));
        }
        return out;
    }

    private static SyntheticTaContent parseTa(String json) {
        if (json == null || json.isBlank()) {
            return new SyntheticTaContent("", "");
        }
        try {
            JsonNode node = MAPPER.readTree(json);
            String t = textOrEmpty(node.get("t"));
            String a = textOrEmpty(node.get("a"));
            return new SyntheticTaContent(t, a);
        } catch (JsonProcessingException e) {
            return new SyntheticTaContent("", "");
        }
    }

    private static String contextHandle(ModelContext modelContext) {
        // No SessionLockedModelContext wrapper: the rust ContextEngine's always-on
        // Mutex replaced the Java per-session decorator (dead MatchContext.fromSession
        // path), so any context reaching here is already the native JNI context.
        if (modelContext instanceof JniModelContext jni) {
            return jni.getContextHandle();
        }
        throw new IllegalStateException("contextHandle() returned no value");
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
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        String text = String.valueOf(value).trim();
        if (text.isEmpty()) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        return text;
    }

    private static String textOrEmpty(JsonNode node) {
        if (node == null || node.isNull()) {
            return "";
        }
        return node.asText();
    }
}