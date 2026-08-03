/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.google.gson.Gson;
import com.openjiuwen.extensions.a2a.common.A2ATransformer;

import java.util.Map;

/**
 * Forwards A2A streaming host events into the SA tool column via the Rust
 * OS-thread bridge ({@code remote_tool_column_bridge}), so
 * {@code TOOL_RESULT_TEXT_DELTA} reaches SSE even when
 * {@code Runner.runAgent} invokes A2A with a null {@code onEvent} consumer
 * (no {@code AgentStreamEventEmitter} in {@code ctx.extra}).
 */
public final class JniRemoteToolColumn {

    private static final Gson GSON = new Gson();

    private JniRemoteToolColumn() {
    }

    private static native boolean nativeHasEmitter();

    private static native void nativeForwardHostEvent(String eventJson, String fallbackToolName);

    private static native void nativeFlushFinalOutput(String resultJson, String fallbackToolName);

    /**
     * Forward a wire-mapped A2A client event when a React tool bridge is bound.
     */
    @SuppressWarnings("unchecked")
    public static void forwardWireEvent(Map<String, Object> mappedWireEvent, String fallbackToolName) {
        if (mappedWireEvent == null || mappedWireEvent.isEmpty()) {
            return;
        }
        try {
            if (!nativeHasEmitter()) {
                return;
            }
            Map<String, Object> hostEvent = A2ATransformer.fromA2aResponse(mappedWireEvent);
            if (hostEvent == null || hostEvent.isEmpty()) {
                return;
            }
            nativeForwardHostEvent(GSON.toJson(hostEvent), fallbackToolName != null ? fallbackToolName : "");
        } catch (Throwable t) {
            // Best-effort: never break the A2A poll loop for UI forwarding.
        }
    }

    /** Flush terminal merged output into the tool column (deduped by tracker). */
    public static void flushFinalOutput(Map<String, Object> mergedResult, String fallbackToolName) {
        if (mergedResult == null || mergedResult.isEmpty()) {
            return;
        }
        try {
            if (!nativeHasEmitter()) {
                return;
            }
            nativeFlushFinalOutput(GSON.toJson(mergedResult), fallbackToolName != null ? fallbackToolName : "");
        } catch (Throwable t) {
            // best-effort
        }
    }
}
