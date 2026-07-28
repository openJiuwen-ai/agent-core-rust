/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.extensions.a2a.common.A2aMapUtils;

import java.util.Collection;
import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;

/** Parses in-flight A2A {@code delegation_progress} events for SA remote tool streaming. */
final class RemoteA2aProgressEventParser {

    private RemoteA2aProgressEventParser() {
    }

    static RemoteDelegationProgressPayload parseProgressPayload(
            Map<String, Object> event,
            AgentCallbackContext ctx,
            String toolName) {
        if (event == null || ctx == null || toolName == null) {
            return null;
        }
        Map<String, Object> metadata = collectProgressMetadata(event);
        if (!isDelegationProgress(metadata, event)) {
            return null;
        }
        String stage = stringOrNull(metadata.get("stage"));
        String mcpTaskId = stringOrNull(metadata.get("mcp_task_id"));
        String a2aTaskId = stringOrNull(metadata.get("a2a_task_id"));
        String message = firstNonBlank(
                stringOrNull(event.get("output")),
                stringOrNull(event.get("response")),
                extractArtifactText(event),
                stringOrNull(metadata.get("message")));
        if (stage == null) {
            return null;
        }
        if (message == null || message.isBlank()) {
            message = "（无正文）";
        }
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        String saSessionId = session != null ? session.getSessionId() : null;
        return RemoteDelegationProgressPayload.builder()
                .saSessionId(saSessionId)
                .stage(stage)
                .message(message)
                .toolName(toolName)
                .mcpTaskId(mcpTaskId)
                .a2aTaskId(a2aTaskId)
                .build();
    }

    static boolean shouldHandleInFlightProgress(String stage) {
        if (stage == null) {
            return false;
        }
        return RemoteDelegationProgressPayload.STAGE_WORKING.equalsIgnoreCase(stage)
                || RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(stage);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> collectProgressMetadata(Map<String, Object> event) {
        Map<String, Object> metadata = new java.util.LinkedHashMap<>();
        Object eventMetadata = event.get("metadata");
        if (eventMetadata instanceof Map<?, ?> metadataMap) {
            metadata.putAll(stringifyKeys(metadataMap));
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

    private static boolean isDelegationProgress(Map<String, Object> metadata, Map<String, Object> event) {
        Object resultType = metadata.get("result_type");
        if (resultType == null) {
            resultType = event.get("result_type");
        }
        return DeferredA2aHandoffSettle.isDelegationProgressType(resultType);
    }

    private static String firstNonBlank(String... values) {
        if (values == null) {
            return null;
        }
        for (String value : values) {
            if (value != null && !value.isBlank()) {
                return value.trim();
            }
        }
        return null;
    }

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new java.util.LinkedHashMap<>();
        map.forEach((key, value) -> result.put(String.valueOf(key), value));
        return result;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
    }
}
