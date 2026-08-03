/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventEmitter;
import com.openjiuwen.extensions.a2a.common.A2aArtifactStatus;
import com.openjiuwen.extensions.a2a.common.A2aMapUtils;

import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;
import com.openjiuwen.core.duplexagent.base.RemoteToolStreamTracker;

/**
 * Forwards incremental A2A artifact text into SA {@link AgentStreamEventEmitter} tool columns.
 * <p>
 * <b>Thin-shell:</b> java-legacy path only. Rust-live invoke/stream uses
 * {@code JniRemoteToolColumn} / rust {@code remote_tool_column_bridge} instead of
 * this bridge (see {@code DuplexAbilityManager#executeSingleToolCallWithA2a}).
 * <p>
 * For ui-agent long-hang MCP tasks, only {@code delegation_progress} with {@code stage=working}
 * (and {@code cancelled}) is surfaced in the remote tool column; {@code input_required} /
 * {@code completed} progress stages are spoken from the SA column instead.
 * <p>
 * Navi barged mid-flight settles as {@code result_type=answer} COMPLETE with the POI list in
 * {@code output} / result artifacts — those must still reach the navi tool column (golden
 * {@code sa-a2a} COMPLETE path).
 */
public final class RemoteA2aStreamBridge {

    private static final AtomicBoolean LEGACY_WARNED = new AtomicBoolean(false);

    private RemoteA2aStreamBridge() {
    }

    public static void forward(
            Map<String, Object> event,
            String toolCallId,
            String toolName,
            RemoteToolStreamTracker tracker,
            AgentStreamEventEmitter emitter) {
        if (LEGACY_WARNED.compareAndSet(false, true)) {
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=remote_a2a_stream_bridge "
                            + "reason=java_a2a_tool_column_path (rust-live uses JniRemoteToolColumn)");
        }
        if (event == null || emitter == null || toolCallId == null || toolCallId.isBlank()) {
            return;
        }
        if (!shouldForwardToToolColumn(event)) {
            return;
        }
        String text = extractArtifactText(event);
        if (text == null || text.isBlank()) {
            return;
        }
        String delta = tracker.toIncrementalDelta(toolCallId, text);
        if (delta.isBlank()) {
            return;
        }
        Map<String, Object> metadata = collectMetadata(event);
        emitter.toolResultTextDelta(
                toolCallId,
                toolName,
                delta,
                resolveDisplayStyle(event),
                A2aArtifactStatus.read(metadata));
    }

    /**
     * After streaming ends, emit any final merged {@code output} not already pushed as deltas
     * (e.g. deferred COMPLETE body that arrived only on the terminal envelope).
     */
    public static void flushFinalOutput(
            Object result,
            String toolCallId,
            String toolName,
            RemoteToolStreamTracker tracker,
            AgentStreamEventEmitter emitter) {
        if (!(result instanceof Map<?, ?> resultMap)
                || emitter == null
                || tracker == null
                || toolCallId == null
                || toolCallId.isBlank()) {
            return;
        }
        Object output = resultMap.get("output");
        if (output == null || String.valueOf(output).isBlank()) {
            output = resultMap.get("response");
        }
        if (output == null || String.valueOf(output).isBlank()) {
            return;
        }
        String text = String.valueOf(output);
        String delta = tracker.toIncrementalDelta(toolCallId, text);
        if (delta.isBlank()) {
            return;
        }
        emitter.toolResultTextDelta(toolCallId, toolName, delta, "result");
    }

    public static AgentStreamEventEmitter resolveEmitter(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getExtra() == null) {
            return null;
        }
        Object emitter = ctx.getExtra().get(AgentStreamEventEmitter.CONTEXT_KEY);
        return emitter instanceof AgentStreamEventEmitter eventEmitter ? eventEmitter : null;
    }

    @SuppressWarnings("unchecked")
    static boolean shouldForwardToToolColumn(Map<String, Object> event) {
        Map<String, Object> metadata = collectMetadata(event);
        Object resultType = metadata.get("result_type");
        if (resultType == null) {
            resultType = event.get("result_type");
        }
        if (resultType == null || String.valueOf(resultType).isBlank()) {
            return true;
        }
        if (DeferredA2aHandoffSettle.isDelegationProgressType(resultType)) {
            String stage = stringOrNull(metadata.get("stage"));
            if (stage == null) {
                return false;
            }
            return RemoteDelegationProgressPayload.STAGE_WORKING.equalsIgnoreCase(stage)
                    || RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(stage);
        }
        // Deferred / terminal navi COMPLETE carries POI (or navistart) as answer — push to tool column.
        if (isAnswerCompleteType(resultType)) {
            return true;
        }
        // Deferred complete artifact marker when result_type was omitted from metadata.
        return "result".equalsIgnoreCase(stringOrNull(metadata.get("display_style")));
    }

    private static boolean isAnswerCompleteType(Object resultType) {
        if (resultType == null) {
            return false;
        }
        String normalized = String.valueOf(resultType).trim();
        return "answer".equalsIgnoreCase(normalized)
                || "complete".equalsIgnoreCase(normalized)
                || "completed".equalsIgnoreCase(normalized);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> collectMetadata(Map<String, Object> event) {
        Map<String, Object> metadata = new LinkedHashMap<>();
        Object eventMetadata = event.get("metadata");
        if (eventMetadata instanceof Map<?, ?> metadataMap) {
            metadata.putAll(A2aMapUtils.stringifyKeys(metadataMap));
        }
        Object meta = event.get("_meta");
        if (meta instanceof Map<?, ?> metaMap) {
            metaMap.forEach((key, value) -> metadata.putIfAbsent(String.valueOf(key), value));
        }
        Object artifacts = event.get("artifacts");
        if (artifacts instanceof Collection<?> artifactList) {
            for (Object artifact : artifactList) {
                if (!(artifact instanceof Map<?, ?> artifactMap)) {
                    continue;
                }
                Object artifactMetadata = ((Map<String, Object>) artifactMap).get("metadata");
                if (artifactMetadata instanceof Map<?, ?> nested) {
                    nested.forEach((key, value) -> metadata.putIfAbsent(String.valueOf(key), value));
                }
            }
        }
        return metadata;
    }

    @SuppressWarnings("unchecked")
    private static String extractArtifactText(Map<String, Object> event) {
        Object output = event.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            return String.valueOf(output);
        }
        Object response = event.get("response");
        if (response != null && !String.valueOf(response).isBlank()) {
            return String.valueOf(response);
        }
        Object artifacts = event.get("artifacts");
        if (!(artifacts instanceof Collection<?> artifactList) || artifactList.isEmpty()) {
            return null;
        }
        StringBuilder builder = new StringBuilder();
        for (Object artifact : artifactList) {
            if (!(artifact instanceof Map<?, ?> artifactMap)) {
                continue;
            }
            String text = A2aMapUtils.extractTextFromParts(
                    ((Map<String, Object>) artifactMap).get("parts"));
            if (text == null || text.isBlank()) {
                continue;
            }
            builder.append(text);
        }
        return builder.isEmpty() ? null : builder.toString();
    }

    @SuppressWarnings("unchecked")
    private static String resolveDisplayStyle(Map<String, Object> event) {
        Object metadata = event.get("metadata");
        if (metadata instanceof Map<?, ?> metadataMap) {
            Object style = ((Map<String, Object>) metadataMap).get("display_style");
            if (style != null && !String.valueOf(style).isBlank()) {
                return String.valueOf(style);
            }
        }
        Object artifacts = event.get("artifacts");
        if (!(artifacts instanceof Collection<?> artifactList)) {
            return null;
        }
        for (Object artifact : artifactList) {
            if (!(artifact instanceof Map<?, ?> artifactMap)) {
                continue;
            }
            Object artifactMetadata = ((Map<String, Object>) artifactMap).get("metadata");
            if (artifactMetadata instanceof Map<?, ?> nested) {
                Object style = ((Map<String, Object>) nested).get("display_style");
                if (style != null && !String.valueOf(style).isBlank()) {
                    return String.valueOf(style);
                }
            }
        }
        return null;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
    }
}
