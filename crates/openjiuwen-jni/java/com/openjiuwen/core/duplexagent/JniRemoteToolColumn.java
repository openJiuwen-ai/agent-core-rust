/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.google.gson.Gson;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.extensions.a2a.common.A2ATransformer;

import java.util.Map;

/**
 * Forwards A2A streaming host events into the SA tool column via the Rust
 * OS-thread bridge ({@code remote_tool_column_bridge}), so
 * {@code TOOL_RESULT_TEXT_DELTA} reaches SSE when
 * {@code Runner.runAgent} invokes A2A with a null {@code onEvent} consumer
 * (no {@code AgentStreamEventEmitter} in {@code ctx.extra}).
 * <p>
 * When duplex {@code onEvent} / {@link RemoteA2aStreamBridge} is already
 * driving the tool column, callers should skip the wire dual-forward path and
 * instead call {@link #forwardHostEvent} from that consumer with an explicit
 * {@code toolCallId} (barge multi-slot safe).
 */
public final class JniRemoteToolColumn {

    private static final Gson GSON = new Gson();

    private JniRemoteToolColumn() {
    }

    private static native boolean nativeHasEmitter();

    private static native void nativeForwardHostEvent(String eventJson, String fallbackToolName);

    private static native void nativeForwardHostEventForCall(
            String eventJson, String fallbackToolName, String toolCallId);

    private static native void nativeFlushFinalOutput(String resultJson, String fallbackToolName);

    private static native void nativeFlushFinalOutputForCall(
            String resultJson, String fallbackToolName, String toolCallId);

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

    /**
     * Forward an already-transformed host event (from {@code onEvent}) into the
     * tool-column slot for {@code toolCallId}.
     */
    public static void forwardHostEvent(
            Map<String, Object> hostEvent, String fallbackToolName, String toolCallId) {
        if (hostEvent == null || hostEvent.isEmpty()) {
            return;
        }
        try {
            if (!nativeHasEmitter()) {
                Loggers.AGENT.info(
                        "[BARGE-ATTR] forwardHostEvent skip reason=no_emitter toolName={} toolCallId={}",
                        fallbackToolName,
                        toolCallId);
                return;
            }
            String name = fallbackToolName != null ? fallbackToolName : "";
            String callId = toolCallId != null ? toolCallId : "";
            Object style = hostEvent.get("display_style");
            if (style == null && hostEvent.get("metadata") instanceof Map<?, ?> meta) {
                style = meta.get("display_style");
            }
            Loggers.AGENT.info(
                    "[BARGE-ATTR] forwardHostEvent toolName={} toolCallId={} displayStyle={} hasCallId={}",
                    name,
                    callId,
                    style,
                    !callId.isBlank());
            if (callId.isBlank()) {
                nativeForwardHostEvent(GSON.toJson(hostEvent), name);
            } else {
                nativeForwardHostEventForCall(GSON.toJson(hostEvent), name, callId);
            }
        } catch (Throwable t) {
            // best-effort
        }
    }

    /** Flush terminal merged output into the tool column (deduped by tracker). */
    public static void flushFinalOutput(Map<String, Object> mergedResult, String fallbackToolName) {
        flushFinalOutput(mergedResult, fallbackToolName, null);
    }

    public static void flushFinalOutput(
            Map<String, Object> mergedResult, String fallbackToolName, String toolCallId) {
        if (mergedResult == null || mergedResult.isEmpty()) {
            return;
        }
        try {
            if (!nativeHasEmitter()) {
                return;
            }
            String name = fallbackToolName != null ? fallbackToolName : "";
            String callId = toolCallId != null ? toolCallId : "";
            if (callId.isBlank()) {
                nativeFlushFinalOutput(GSON.toJson(mergedResult), name);
            } else {
                nativeFlushFinalOutputForCall(GSON.toJson(mergedResult), name, callId);
            }
        } catch (Throwable t) {
            // best-effort
        }
    }
}
