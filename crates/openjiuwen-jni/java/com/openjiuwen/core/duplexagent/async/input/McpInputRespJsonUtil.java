/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.input;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Parses {@code input_resp} JSON from LLM assistant text or tool-call arguments.
 * Shared by Path A/B routing ({@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail}) and planned Path C virtual tool.
 * Path B tool delivery uses {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail#beforeToolCall}, not {@link com.openjiuwen.core.foundation.tool.mcp.McpTool}
 * alone — see {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail}.
 */
public final class McpInputRespJsonUtil {

    public static final String INPUT_RESP_KEY = "input_resp";

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final Pattern FENCE_PATTERN =
            Pattern.compile("```(?:json)?\\s*([\\s\\S]*?)```", Pattern.CASE_INSENSITIVE);

    private static final List<String> NESTED_PAYLOAD_FIELDS = List.of(
            "actionInfo", "sopInfo", "action_info", "sop_info");

    private McpInputRespJsonUtil() {
    }

    public static Optional<Map<String, Object>> parseRootInputResp(String assistantText) {
        if (assistantText == null || assistantText.isBlank()) {
            return Optional.empty();
        }
        for (String candidate : candidateJsonBodies(assistantText.trim())) {
            Optional<Map<String, Object>> parsed = parseJsonObject(candidate);
            if (parsed.isEmpty()) {
                continue;
            }
            Optional<Map<String, Object>> inputResp = extractInputRespMap(parsed.get());
            if (inputResp.isPresent()) {
                return inputResp;
            }
        }
        return Optional.empty();
    }

    /**
     * Extract {@code input_resp} from tool invocation arguments (Map or JSON string field).
     */
    @SuppressWarnings("unchecked")
    public static Optional<Map<String, Object>> parseInputRespFromToolArgs(Map<String, Object> args) {
        if (args == null || args.isEmpty()) {
            return Optional.empty();
        }
        Optional<Map<String, Object>> direct = parseInputRespValue(args.get(INPUT_RESP_KEY));
        if (direct.isPresent()) {
            return direct;
        }
        for (String nestedField : NESTED_PAYLOAD_FIELDS) {
            Optional<Map<String, Object>> nested = parseInputRespValue(args.get(nestedField));
            if (nested.isPresent()) {
                return nested;
            }
        }
        return Optional.empty();
    }

    @SuppressWarnings("unchecked")
    private static Optional<Map<String, Object>> parseInputRespValue(Object raw) {
        if (raw instanceof Map<?, ?> map) {
            Map<String, Object> stringKeyMap = toStringKeyMap(map);
            if (stringKeyMap.containsKey(INPUT_RESP_KEY)) {
                return extractInputRespMap(stringKeyMap);
            }
            if (stringKeyMap.containsKey("mcp_task_id") && stringKeyMap.containsKey("correlation_id")) {
                return Optional.of(stringKeyMap);
            }
            return Optional.empty();
        }
        if (raw instanceof String s && !s.isBlank()) {
            Optional<Map<String, Object>> parsed = parseJsonObject(s.trim());
            if (parsed.isEmpty()) {
                return Optional.empty();
            }
            Map<String, Object> root = parsed.get();
            if (root.containsKey(INPUT_RESP_KEY)) {
                return extractInputRespMap(root);
            }
            if (root.containsKey("mcp_task_id") && root.containsKey("correlation_id")) {
                return Optional.of(root);
            }
        }
        return Optional.empty();
    }

    /**
     * Validate {@code input_resp} against a waiting pending entry and complete the registry.
     *
     * @return elicitation content when completion succeeded
     */
    public static Optional<Map<String, Object>> tryCompletePending(
            Map<String, Object> inputResp,
            String sessionId) {
        if (inputResp == null || inputResp.isEmpty() || sessionId == null) {
            return Optional.empty();
        }
        String correlationId = stringField(inputResp, "correlation_id");
        String mcpTaskId = stringField(inputResp, "mcp_task_id");
        if (correlationId == null || mcpTaskId == null) {
            return Optional.empty();
        }

        McpPendingInputRegistry registry = McpPendingInputRegistry.getInstance();
        Optional<McpPendingInputRegistry.PendingMcpInput> pendingOpt =
                registry.findByCorrelation(correlationId);
        if (pendingOpt.isEmpty()) {
            return Optional.empty();
        }
        McpPendingInputRegistry.PendingMcpInput pending = pendingOpt.get();
        if (pending.completed() || !sessionId.equals(pending.sessionId())) {
            return Optional.empty();
        }
        if (!mcpTaskId.equals(pending.mcpTaskId())) {
            return Optional.empty();
        }

        Optional<Map<String, Object>> contentOpt =
                validateAndExtractContent(inputResp, correlationId, mcpTaskId);
        if (contentOpt.isEmpty()) {
            return Optional.empty();
        }
        return registry.complete(correlationId, contentOpt.get()) ? contentOpt : Optional.empty();
    }

    public static Optional<Map<String, Object>> validateAndExtractContent(
            Map<String, Object> inputResp,
            String expectedCorrelationId,
            String expectedMcpTaskId) {
        if (inputResp == null || inputResp.isEmpty()) {
            return Optional.empty();
        }
        String correlationId = stringField(inputResp, "correlation_id");
        String mcpTaskId = stringField(inputResp, "mcp_task_id");
        if (expectedCorrelationId != null && !expectedCorrelationId.equals(correlationId)) {
            return Optional.empty();
        }
        if (expectedMcpTaskId != null && !expectedMcpTaskId.equals(mcpTaskId)) {
            return Optional.empty();
        }
        Map<String, Object> content = extractContent(inputResp);
        return content.isEmpty() ? Optional.empty() : Optional.of(content);
    }

    public static Map<String, Object> extractContent(Map<String, Object> inputResp) {
        Object contentRaw = inputResp.get("content");
        if (contentRaw instanceof Map<?, ?> contentMap) {
            return toStringKeyMap(contentMap);
        }
        if (contentRaw != null && !String.valueOf(contentRaw).isBlank()) {
            return Map.of("text", String.valueOf(contentRaw));
        }
        return Map.of();
    }

    public static String buildExampleContentJson(Map<String, Object> requestedSchema) {
        Map<String, Object> example = new LinkedHashMap<>();
        Object requiredRaw = requestedSchema != null ? requestedSchema.get("required") : null;
        if (requiredRaw instanceof Iterable<?> requiredKeys) {
            for (Object keyObj : requiredKeys) {
                if (keyObj != null) {
                    example.put(String.valueOf(keyObj), "<填写该字段>");
                }
            }
        }
        if (example.isEmpty() && requestedSchema != null) {
            Object propertiesRaw = requestedSchema.get("properties");
            if (propertiesRaw instanceof Map<?, ?> properties && !properties.isEmpty()) {
                Object firstKey = properties.keySet().iterator().next();
                if (firstKey != null) {
                    example.put(String.valueOf(firstKey), "<填写该字段>");
                }
            }
        }
        if (example.isEmpty()) {
            example.put("text", "<填写输入内容>");
        }
        try {
            return MAPPER.writeValueAsString(example);
        } catch (Exception e) {
            return "{\"text\": \"<填写输入内容>\"}";
        }
    }

    private static Optional<Map<String, Object>> extractInputRespMap(Map<String, Object> root) {
        Object inputRespRaw = root.get(INPUT_RESP_KEY);
        if (inputRespRaw instanceof Map<?, ?> inputRespMap) {
            return Optional.of(toStringKeyMap(inputRespMap));
        }
        return Optional.empty();
    }

    private static Iterable<String> candidateJsonBodies(String text) {
        java.util.List<String> candidates = new java.util.ArrayList<>();
        Matcher matcher = FENCE_PATTERN.matcher(text);
        while (matcher.find()) {
            String fenced = matcher.group(1);
            if (fenced != null && !fenced.isBlank()) {
                candidates.add(fenced.trim());
            }
        }
        candidates.add(text);
        return candidates;
    }

    private static Optional<Map<String, Object>> parseJsonObject(String json) {
        try {
            Map<String, Object> map = MAPPER.readValue(json, new TypeReference<>() {});
            return Optional.of(map);
        } catch (Exception ignored) {
            return Optional.empty();
        }
    }

    private static Map<String, Object> toStringKeyMap(Map<?, ?> source) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : source.entrySet()) {
            if (entry.getKey() != null) {
                result.put(String.valueOf(entry.getKey()), entry.getValue());
            }
        }
        return result;
    }

    public static String stringField(Map<String, Object> map, String key) {
        Object value = map.get(key);
        return value != null ? String.valueOf(value) : null;
    }
}
