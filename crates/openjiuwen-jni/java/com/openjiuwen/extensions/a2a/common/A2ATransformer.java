/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import java.util.*;

/**
 * A2A transformer — converts between openjiuwen and A2A formats.
 * <p>
 * Mirrors Python's {@code A2ATransformer} in
 * {@code openjiuwen.extensions.a2a.a2a_transformer}.
 */
public final class A2ATransformer {

    private A2ATransformer() {
    }

    /** Convert openjiuwen inputs to A2A request format. */
    public static Map<String, Object> toA2aRequest(Object request) {
        if (!(request instanceof Map<?, ?> rawRequest)) {
            String typeName = request == null ? "null" : request.getClass().getSimpleName();
            throw new IllegalArgumentException("request must be a Map, got " + typeName);
        }

        Map<String, Object> inputs = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : rawRequest.entrySet()) {
            inputs.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        return toA2aRequest(inputs);
    }

    /** Convert openjiuwen inputs to A2A request format. */
    public static Map<String, Object> toA2aRequest(Map<String, Object> inputs) {
        if (inputs == null) {
            throw new IllegalArgumentException("request must be a Map, got null");
        }

        Map<String, Object> message = new LinkedHashMap<>();
        message.put("message_id", UUID.randomUUID().toString().replace("-", ""));
        message.put("role", "ROLE_USER");

        Object sessionId = inputs.get("sessionId");
        if (sessionId == null || String.valueOf(sessionId).isBlank()) {
            sessionId = inputs.get("conversation_id");
        }
        if (sessionId != null && !String.valueOf(sessionId).isBlank()) {
            message.put("context_id", String.valueOf(sessionId));
        }
        Object explicitTaskId = inputs.get("task_id");
        if (explicitTaskId != null && !String.valueOf(explicitTaskId).isBlank()) {
            message.put("task_id", String.valueOf(explicitTaskId));
        }

        Object query = inputs.get("query");
        if (query == null || String.valueOf(query).isBlank()) {
            query = inputs.get("question");
        }
        if (query != null && !String.valueOf(query).isBlank()) {
            message.put("parts", List.of(Map.of("text", String.valueOf(query))));
        } else {
            message.put("parts", List.of());
        }

        Map<String, Object> messageMetadata = collectMessageMetadata(inputs);
        if (!messageMetadata.isEmpty()) {
            message.put("metadata", messageMetadata);
        }

        Map<String, Object> request = new LinkedHashMap<>();
        request.put("message", message);
        return request;
    }

    /**
     * Collects wire metadata for the outbound A2A {@code message.metadata} field.
     * <p>
     * Explicit {@code inputs.metadata} is merged first; remaining non-reserved input keys
     * are copied into the same map so callers can pass ad-hoc fields without a subclass.
     */
    static Map<String, Object> collectMessageMetadata(Map<String, Object> inputs) {
        Map<String, Object> messageMetadata = new LinkedHashMap<>();
        Object explicitMetadata = inputs.get("metadata");
        if (explicitMetadata instanceof Map<?, ?> metadataMap) {
            for (Map.Entry<?, ?> entry : metadataMap.entrySet()) {
                if (entry.getValue() != null) {
                    messageMetadata.put(String.valueOf(entry.getKey()), entry.getValue());
                }
            }
        }
        for (Map.Entry<String, Object> entry : inputs.entrySet()) {
            String key = entry.getKey();
            if (isReservedInputKey(key) || entry.getValue() == null) {
                continue;
            }
            messageMetadata.put(key, entry.getValue());
        }
        return messageMetadata;
    }

    private static boolean isReservedInputKey(String key) {
        return "query".equals(key)
                || "question".equals(key)
                || "sessionId".equals(key)
                || "conversation_id".equals(key)
                || "task_id".equals(key)
                || "metadata".equals(key);
    }

    /** Convert an inbound A2A message to openjiuwen agent inputs. */
    public static Map<String, Object> fromA2aMessage(Map<String, Object> a2aMessage) {
        if (a2aMessage == null) {
            throw new IllegalArgumentException("A2A message must not be null");
        }
        Map<String, Object> inputs = new LinkedHashMap<>();
        String query = A2aMapUtils.extractTextFromParts(a2aMessage.get("parts"));
        if (query == null && a2aMessage.get("metadata") instanceof Map<?, ?> metadataMap) {
            query = A2aMapUtils.firstNonBlank(
                    A2aMapUtils.stringOrNull(metadataMap.get("query")),
                    A2aMapUtils.stringOrNull(metadataMap.get("question")));
        }
        if (query == null) {
            query = A2aMapUtils.firstNonBlank(
                    A2aMapUtils.stringOrNull(a2aMessage.get("query")),
                    A2aMapUtils.stringOrNull(a2aMessage.get("question")));
        }
        if (query != null) {
            inputs.put("query", query);
        }
        Object contextId = a2aMessage.get("context_id");
        if (contextId != null) {
            String contextIdText = String.valueOf(contextId);
            inputs.put("sessionId", contextIdText);
            inputs.put("conversation_id", contextIdText);
        }
        Object taskId = a2aMessage.get("task_id");
        if (taskId != null) {
            inputs.put("task_id", String.valueOf(taskId));
        }
        if (a2aMessage.get("metadata") instanceof Map<?, ?> metadataMap) {
            for (Map.Entry<?, ?> entry : metadataMap.entrySet()) {
                inputs.put(String.valueOf(entry.getKey()), entry.getValue());
            }
        }
        return inputs;
    }

    /**
     * Convert A2A response to openjiuwen result format. Thin shell: the actual
     * transform (task / message / status_update / artifact_update branches, plus
     * the {@code List[0] + fallback} array shape) lives in Rust
     * {@code transformer::from_a2a_response} and is reached via
     * {@code JniA2aClient.fromA2aResponse} (native {@code nativeFromA2aResponse}).
     * The Java side only serializes the raw wire-map to JSON; Rust returns the
     * merged {@code {task_id, sessionId, status, artifacts, metadata,
     * [output], [event_kind]}} map. On any failure an empty completed-shell is
     * returned (matching the prior {@code buildAgentResult(null,null,"completed",..)}).
     */
    public static Map<String, Object> fromA2aResponse(Object response) {
        return com.openjiuwen.jni.JniA2aClient.fromA2aResponse(response);
    }

    /**
     * Convert A2A response to openjiuwen result format. Thin shell delegating to
     * Rust (see {@link #fromA2aResponse(Object)}); kept for callers that pass a
     * typed {@code Map<String,Object>} directly.
     */
    public static Map<String, Object> fromA2aResponse(Map<String, Object> response) {
        return com.openjiuwen.jni.JniA2aClient.fromA2aResponse(response);
    }

    public static boolean hasTextParts(Object rawParts) {
        return A2aMapUtils.hasTextParts(rawParts);
    }

    public static String extractTextFromParts(Object rawParts) {
        return A2aMapUtils.extractTextFromParts(rawParts);
    }

    private static Map<String, Object> messageToResult(Map<String, Object> message) {
        List<Map<String, Object>> parts = normalizeParts(message.get("parts"));
        Map<String, Object> artifact = new LinkedHashMap<>();
        artifact.put("artifactId", "message");
        artifact.put("parts", parts);
        artifact.put("metadata", Map.of());
        return buildAgentResult(
                A2aMapUtils.stringOrNull(message.get("task_id")),
                A2aMapUtils.stringOrNull(message.get("context_id")),
                "completed",
                List.of(artifact),
                A2aMapUtils.mapOrEmpty(message.get("metadata")));
    }

    private static Map<String, Object> taskToResult(Map<String, Object> task) {
        List<Map<String, Object>> artifacts = normalizeArtifacts(task.get("artifacts"));
        if (!artifacts.isEmpty()) {
            return buildAgentResult(
                    A2aMapUtils.stringOrNull(task.getOrDefault("id", task.get("task_id"))),
                    A2aMapUtils.stringOrNull(task.get("context_id")),
                    toOjwStatus(extractState(task.get("status"))),
                    artifacts,
                    A2aMapUtils.mapOrEmpty(task.get("metadata")));
        }
        Map<String, Object> fromStatusMessage = resultFromStatusMessage(task.get("status"));
        if (fromStatusMessage != null) {
            fromStatusMessage.put("task_id", A2aMapUtils.stringOrNull(task.getOrDefault("id", task.get("task_id"))));
            fromStatusMessage.put("sessionId", A2aMapUtils.stringOrNull(task.get("context_id")));
            fromStatusMessage.put("status", toOjwStatus(extractState(task.get("status"))));
            return fromStatusMessage;
        }
        return buildAgentResult(
                A2aMapUtils.stringOrNull(task.getOrDefault("id", task.get("task_id"))),
                A2aMapUtils.stringOrNull(task.get("context_id")),
                toOjwStatus(extractState(task.get("status"))),
                artifacts,
                A2aMapUtils.mapOrEmpty(task.get("metadata")));
    }

    private static Map<String, Object> resultFromStatusMessage(Object status) {
        if (!(status instanceof Map<?, ?> statusMap)) {
            return null;
        }
        Object message = A2aMapUtils.stringifyKeys(statusMap).get("message");
        if (!(message instanceof Map<?, ?> messageMap)) {
            return null;
        }
        Map<String, Object> normalizedMessage = A2aMapUtils.stringifyKeys(messageMap);
        String text = A2aMapUtils.extractTextFromParts(normalizedMessage.get("parts"));
        if (text == null || text.isBlank()) {
            return null;
        }
        return messageToResult(normalizedMessage);
    }

    private static Map<String, Object> buildAgentResult(
            String taskId,
            String sessionId,
            String status,
            List<Map<String, Object>> artifacts,
            Map<String, Object> metadata) {
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("task_id", taskId);
        result.put("sessionId", sessionId);
        result.put("status", status);
        result.put("artifacts", artifacts == null ? List.of() : artifacts);
        result.put("metadata", metadata == null ? Map.of() : metadata);
        return result;
    }

    private static List<Map<String, Object>> normalizeArtifacts(Object rawArtifacts) {
        if (!(rawArtifacts instanceof Collection<?> collection)) {
            return List.of();
        }
        List<Map<String, Object>> artifacts = new ArrayList<>();
        for (Object artifact : collection) {
            if (artifact instanceof Map<?, ?> map) {
                artifacts.add(normalizeArtifact(A2aMapUtils.stringifyKeys(map)));
            }
        }
        return artifacts;
    }

    private static Map<String, Object> normalizeArtifact(Map<String, Object> artifact) {
        Map<String, Object> normalized = new LinkedHashMap<>();
        normalized.put("artifactId", A2aMapUtils.stringOrNull(
                artifact.getOrDefault("artifact_id", artifact.get("artifactId"))));
        normalized.put("name", A2aMapUtils.stringOrNull(artifact.get("name")));
        normalized.put("description", A2aMapUtils.stringOrNull(artifact.get("description")));
        normalized.put("parts", normalizeParts(artifact.get("parts")));
        normalized.put("metadata", A2aMapUtils.mapOrEmpty(artifact.get("metadata")));
        return normalized;
    }

    private static List<Map<String, Object>> normalizeParts(Object rawParts) {
        if (!(rawParts instanceof Collection<?> collection)) {
            return List.of();
        }
        List<Map<String, Object>> parts = new ArrayList<>();
        for (Object part : collection) {
            if (part instanceof Map<?, ?> map) {
                parts.add(A2aMapUtils.stringifyKeys(map));
            }
        }
        return parts;
    }

    private static String extractState(Object status) {
        if (status instanceof Map<?, ?> map) {
            Object state = A2aMapUtils.stringifyKeys(map).get("state");
            return state == null ? null : String.valueOf(state);
        }
        return status == null ? null : String.valueOf(status);
    }

    private static String toOjwStatus(String state) {
        if (state == null || state.isBlank()) {
            return "unknown";
        }
        return switch (state) {
            case "TASK_STATE_SUBMITTED", "submitted" -> "submitted";
            case "TASK_STATE_WORKING", "working" -> "working";
            case "TASK_STATE_COMPLETED", "completed" -> "completed";
            case "TASK_STATE_FAILED", "TASK_STATE_REJECTED", "failed" -> "failed";
            case "TASK_STATE_CANCELED", "canceled" -> "canceled";
            case "TASK_STATE_INPUT_REQUIRED", "TASK_STATE_AUTH_REQUIRED", "input-required" -> "input-required";
            default -> "unknown";
        };
    }
}
