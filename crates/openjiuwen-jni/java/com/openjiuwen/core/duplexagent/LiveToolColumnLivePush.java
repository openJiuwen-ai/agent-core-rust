/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

/**
 * Process-wide hook so mid-flight A2A tool-column deltas can reach a live SSE
 * sink (demo {@code LiveChatToolColumnHub}) without waiting for
 * {@code Runner.runAgentStreaming} {@code Iterator.next()} — the React worker
 * is often blocked inside remote invoke when frames arrive.
 * <p>
 * Host apps register a {@link Handler} at startup. Rust
 * {@code remote_tool_column_bridge} calls {@link #push} via JNI after each
 * forwarded delta.
 */
public final class LiveToolColumnLivePush {

    @FunctionalInterface
    public interface Handler {
        /** @return true when a live SSE sink accepted the chunk */
        boolean onDelta(
                String sessionId,
                String toolCallId,
                String toolName,
                String text,
                String displayStyle);
    }

    private static volatile Handler HANDLER;

    private LiveToolColumnLivePush() {
    }

    public static void setHandler(Handler handler) {
        HANDLER = handler;
    }

    /**
     * Invoked from native / JNI when an A2A frame was forwarded to the tool column.
     *
     * @return true when a live SSE sink accepted the chunk (caller may skip
     *         session-emitter write to avoid double-send)
     */
    public static boolean push(
            String sessionId,
            String toolCallId,
            String toolName,
            String text,
            String displayStyle) {
        Handler handler = HANDLER;
        if (handler == null || text == null || text.isBlank()) {
            return false;
        }
        if (sessionId == null || sessionId.isBlank()) {
            return false;
        }
        try {
            return handler.onDelta(
                    sessionId,
                    toolCallId != null ? toolCallId : "",
                    toolName != null ? toolName : "",
                    text,
                    displayStyle);
        } catch (Throwable t) {
            // Best-effort: never break the A2A poll loop.
            return false;
        }
    }
}
