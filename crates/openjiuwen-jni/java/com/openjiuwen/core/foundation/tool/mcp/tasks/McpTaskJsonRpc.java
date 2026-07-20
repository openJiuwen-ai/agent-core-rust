/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import com.fasterxml.jackson.databind.ObjectMapper;
import io.modelcontextprotocol.spec.McpSchema;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Parses MCP task payloads and converts tool results.
 * <p>
 * Honors the MCP Tasks extension specification
 * ({@code io.modelcontextprotocol/tasks}): {@code pollIntervalMs}/{@code ttlMs}
 * field names, {@code inputRequests} on {@code input_required}, the inlined
 * {@code result}/{@code error} on terminal states, and {@code tasks/update}
 * for submitting client responses to outstanding {@code inputRequests}.
 * Legacy payloads using the unsuffixed {@code pollInterval}/{@code ttl} names
 * are still accepted. User request {@code _meta} is merged with the task
 * client-capability declaration ("user intent wins").
 */
final class McpTaskJsonRpc {

    private static final ObjectMapper OBJECT_MAPPER = new ObjectMapper();
    private static final Logger LOG = LoggerFactory.getLogger(McpTaskJsonRpc.class);

    /** Capability declaration key placed under {@code _meta} for the tasks extension. */
    static final String CLIENT_CAPABILITIES_META_KEY = "io.modelcontextprotocol/clientCapabilities";

    private McpTaskJsonRpc() {
    }

    static Map<String, Object> buildTaskToolCallParams(
            String toolName, Map<String, Object> arguments, long ttlMs, Map<String, Object> meta) {
        Map<String, Object> params = new LinkedHashMap<>();
        params.put("name", toolName);
        params.put("arguments", arguments == null ? Map.of() : arguments);
        params.put("task", Map.of("ttl", ttlMs));
        params.put("_meta", buildMergedMeta(meta));
        return params;
    }

    /**
     * Merges the user request {@code _meta} with the task client-capability declaration.
     * <p>
     * The capability declaration is always present so the server treats the request as
     * task-augmented. User keys are applied afterwards, so a caller may override the
     * capability key if it intentionally wants a different value ("user intent wins").
     */
    private static Map<String, Object> buildMergedMeta(Map<String, Object> userMeta) {
        Map<String, Object> merged = new LinkedHashMap<>();
        merged.put(CLIENT_CAPABILITIES_META_KEY, Map.of(
                "extensions", Map.of("io.modelcontextprotocol/tasks", Map.of())));
        if (userMeta != null && !userMeta.isEmpty()) {
            merged.putAll(userMeta);
        }
        return Map.copyOf(merged);
    }

    static Map<String, Object> buildGetTaskParams(String taskId) {
        return Map.of("taskId", taskId);
    }

    static Map<String, Object> buildTaskResultParams(String taskId) {
        return Map.of("taskId", taskId);
    }

    /**
     * Builds {@code tasks/update} params carrying client responses to outstanding
     * {@code inputRequests}. Per spec, {@code inputResponses} is keyed by the same
     * identifiers the server used in {@code inputRequests}.
     */
    static Map<String, Object> buildTaskUpdateParams(String taskId, Map<String, Object> inputResponses) {
        Map<String, Object> params = new LinkedHashMap<>();
        params.put("taskId", taskId);
        params.put("inputResponses", inputResponses == null ? Map.of() : inputResponses);
        return params;
    }

    static boolean isDirectToolResult(Map<String, Object> response) {
        if (response == null || response.isEmpty()) {
            return false;
        }
        if (response.containsKey("task") && response.get("task") instanceof Map<?, ?> taskMap
                && taskMap.containsKey("taskId")) {
            return false;
        }
        // Spec: a CreateTaskResult / tasks/get response carries taskId + status at the
        // top level (no "task" wrapper), so it is not a direct CallToolResult.
        if (response.containsKey("taskId") && response.containsKey("status")) {
            return false;
        }
        return response.containsKey("content") || Boolean.TRUE.equals(response.get("isError"));
    }

    static McpTaskState parseTaskState(Map<String, Object> response) {
        Map<String, Object> taskMap = extractTaskMap(response);
        String taskId = stringValue(taskMap.get("taskId"));
        if (taskId == null || taskId.isBlank()) {
            throw new IllegalStateException("Task response missing taskId: " + response);
        }
        String statusRaw = stringValue(taskMap.get("status"));
        McpTaskStatus status = McpTaskStatus.fromValue(statusRaw);
        long pollInterval = longValue(firstPresent(taskMap, "pollIntervalMs", "pollInterval"), 1_000L);
        Long ttl = null;
        Object ttlMsRaw = taskMap.get("ttlMs");
        if (ttlMsRaw != null) {
            ttl = longValue(ttlMsRaw, 0L);
        } else {
            Object ttlRaw = taskMap.get("ttl");
            if (ttlRaw != null) {
                ttl = longValue(ttlRaw, 0L);
            }
        }
        String statusMessage = stringValue(taskMap.get("statusMessage"));
        Map<String, Object> inputRequests = mapValue(taskMap.get("inputRequests"));
        Object finalResult = taskMap.get("result");
        if (finalResult == null && taskMap.get("error") != null) {
            finalResult = taskMap.get("error");
        }
        return new McpTaskState(taskId, status, statusMessage, pollInterval, ttl, inputRequests, finalResult);
    }

    static Map<String, Object> extractTaskMap(Map<String, Object> response) {
        Object task = response.get("task");
        if (task instanceof Map<?, ?> taskMap) {
            return McpSdkRpcSupport.toPlainMap(taskMap);
        }
        // Spec: tasks/get and CreateTaskResult inline task fields at the top level.
        return response;
    }

    static McpSchema.CallToolResult toCallToolResult(Map<String, Object> response) {
        if (response == null || response.isEmpty()) {
            return McpSchema.CallToolResult.builder().isError(true).addTextContent("Empty tool result").build();
        }
        return OBJECT_MAPPER.convertValue(response, McpSchema.CallToolResult.class);
    }

    /**
     * Extracts the first {@code elicitation/create} entry from {@code inputRequests}
     * (key + params), or {@code null} when none is present. Per the agreed behavior
     * the client surfaces only the first elicitation to the user.
     */
    static InputRequestEntry firstElicitationRequest(Map<String, Object> inputRequests) {
        if (inputRequests == null || inputRequests.isEmpty()) {
            return null;
        }
        for (Map.Entry<String, Object> entry : inputRequests.entrySet()) {
            Object value = entry.getValue();
            if (!(value instanceof Map<?, ?> requestMap)) {
                continue;
            }
            String method = stringValue(requestMap.get("method"));
            if (!"elicitation/create".equals(method)) {
                LOG.debug("[MCP-TASK] skipping non-elicitation inputRequest key={} method={}", entry.getKey(), method);
                continue;
            }
            Object params = requestMap.get("params");
            Map<String, Object> paramsMap = mapValue(params);
            return new InputRequestEntry(entry.getKey(), paramsMap);
        }
        return null;
    }

    /**
     * Builds the {@code inputResponses} payload for a single elicitation key from
     * an {@link McpSchema.ElicitResult}.
     */
    static Map<String, Object> elicitResultToInputResponse(McpSchema.ElicitResult result) {
        Map<String, Object> response = new LinkedHashMap<>();
        McpSchema.ElicitResult.Action action = result != null && result.action() != null
                ? result.action()
                : McpSchema.ElicitResult.Action.DECLINE;
        response.put("action", action.name().toLowerCase(java.util.Locale.ROOT));
        if (result != null && result.content() != null && !result.content().isEmpty()) {
            response.put("content", result.content());
        }
        return response;
    }

    /**
     * Record of a single outstanding input request: its key (for matching the
     * response) and the deserialized {@code params} (carrying message/schema).
     */
    record InputRequestEntry(String key, Map<String, Object> params) {
    }

    private static String stringValue(Object raw) {
        return raw == null ? null : String.valueOf(raw);
    }

    private static long longValue(Object raw, long defaultValue) {
        if (raw == null) {
            return defaultValue;
        }
        if (raw instanceof Number number) {
            return number.longValue();
        }
        try {
            return Long.parseLong(String.valueOf(raw));
        } catch (NumberFormatException ignored) {
            return defaultValue;
        }
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> mapValue(Object raw) {
        if (raw instanceof Map<?, ?> map) {
            return McpSdkRpcSupport.toPlainMap(map);
        }
        if (raw == null) {
            return Map.of();
        }
        try {
            return OBJECT_MAPPER.convertValue(raw, new com.fasterxml.jackson.core.type.TypeReference<>() {
            });
        } catch (IllegalArgumentException error) {
            LOG.debug("[MCP-TASK] failed to coerce value to map: {}", error.getMessage());
            return Map.of();
        }
    }

    private static Object firstPresent(Map<String, Object> map, String... keys) {
        for (String key : keys) {
            if (map.get(key) != null) {
                return map.get(key);
            }
        }
        return null;
    }
}
