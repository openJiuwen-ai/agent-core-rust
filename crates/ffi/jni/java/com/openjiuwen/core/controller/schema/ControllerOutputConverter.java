/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.schema;

import com.openjiuwen.core.session.stream.OutputSchema;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Converts controller-level {@link ControllerOutput} / {@link ControllerOutputChunk}
 * into the standard agent invoke/stream contract used by {@code ReActAgent}:
 * {@code {"output": "...", "result_type": "answer|error|interrupt"}}.
 */
public final class ControllerOutputConverter {

    private ControllerOutputConverter() {
    }

    /**
     * Convert batch controller output to the standard agent invoke result map.
     */
    public static Map<String, Object> toInvokeResult(ControllerOutput output) {
        if (output == null) {
            return emptyAnswer();
        }

        Map<String, Object> dataMap = output.getDataAsMap();
        if (dataMap != null) {
            return normalizeInvokeMap(dataMap);
        }

        if (output.getData() instanceof List<?> rawList) {
            List<OutputSchema> interactions = extractInteractionSchemas(rawList);
            if (!interactions.isEmpty()) {
                Map<String, Object> interrupt = new LinkedHashMap<>();
                interrupt.put("result_type", "interrupt");
                interrupt.put("interactions", interactions);
                return interrupt;
            }
            Map<String, Object> fromSchemas = extractAnswerFromOutputSchemas(rawList);
            if (fromSchemas != null) {
                return fillOutputFromLlmOutputChunks(rawList, fromSchemas);
            }
            Map<String, Object> fromChunks = extractAnswerFromChunks(rawList);
            if (fromChunks != null) {
                return fillOutputFromLlmOutputChunks(rawList, fromChunks);
            }
        }

        return emptyAnswer();
    }

    private static Map<String, Object> extractAnswerFromChunks(List<?> chunks) {
        for (Object item : chunks) {
            if (!(item instanceof ControllerOutputChunk chunk)) {
                continue;
            }
            Map<String, Object> answer = extractAnswerFromChunk(chunk);
            if (answer != null) {
                return answer;
            }
        }
        return new LinkedHashMap<>();
    }

    private static Map<String, Object> extractAnswerFromChunk(ControllerOutputChunk chunk) {
        if (chunk == null || chunk.getControllerPayload() == null) {
            return new LinkedHashMap<>();
        }
        ControllerOutputPayload payload = chunk.getControllerPayload();
        if (!EventType.TASK_COMPLETION.getValue().equals(payload.getType())) {
            return new LinkedHashMap<>();
        }
        return extractAnswerFromPayload(payload);
    }

    private static Map<String, Object> extractAnswerFromPayload(ControllerOutputPayload payload) {
        if (payload == null || payload.getData() == null) {
            return new LinkedHashMap<>();
        }
        for (DataFrame frame : payload.getData()) {
            if (frame instanceof DataFrame.JsonDataFrame jsonFrame && jsonFrame.data() != null) {
                Map<String, Object> data = jsonFrame.data();
                if (data.containsKey("output") || data.containsKey("result_type")) {
                    return normalizeInvokeMap(data);
                }
            }
            if (frame instanceof DataFrame.TextDataFrame textFrame
                    && textFrame.text() != null
                    && !textFrame.text().isBlank()) {
                return Map.of("output", textFrame.text(), "result_type", "answer");
            }
        }
        return new LinkedHashMap<>();
    }

    private static Map<String, Object> extractAnswerFromOutputSchemas(List<?> rawList) {
        OutputSchema finalAnswer = null;
        for (int i = rawList.size() - 1; i >= 0; i--) {
            Object item = rawList.get(i);
            if (item instanceof OutputSchema schema
                    && ("workflow_final".equals(schema.getType()) || "answer".equals(schema.getType()))) {
                finalAnswer = schema;
                break;
            }
        }
        if (finalAnswer == null || !(finalAnswer.getPayload() instanceof Map<?, ?> payloadMap)) {
            return new LinkedHashMap<>();
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> payload = (Map<String, Object>) payloadMap;
        if (payload.containsKey("output") || payload.containsKey("result_type")) {
            return normalizeInvokeMap(payload);
        }
        return new LinkedHashMap<>();
    }

    private static List<OutputSchema> extractInteractionSchemas(List<?> rawList) {
        List<OutputSchema> interactions = new ArrayList<>();
        for (Object item : rawList) {
            if (item instanceof OutputSchema schema && "__interaction__".equals(schema.getType())) {
                interactions.add(schema);
            }
        }
        return interactions;
    }

    private static Map<String, Object> normalizeInvokeMap(Map<?, ?> source) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : source.entrySet()) {
            result.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        result.putIfAbsent("result_type", "answer");
        return result;
    }

    /**
     * When ReAct streaming stripped {@code output} from task_completion, rebuild it from
     * {@code llm_output} chunks collected during {@link Controller#invoke}.
     */
    private static Map<String, Object> fillOutputFromLlmOutputChunks(
            List<?> rawList, Map<String, Object> candidate) {
        Object output = candidate.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            return candidate;
        }
        String aggregated = aggregateLlmOutputContent(rawList);
        if (aggregated == null || aggregated.isBlank()) {
            return candidate;
        }
        Map<String, Object> result = new LinkedHashMap<>(candidate);
        result.put("output", aggregated);
        return result;
    }

    private static String aggregateLlmOutputContent(List<?> rawList) {
        StringBuilder builder = new StringBuilder();
        for (Object item : rawList) {
            if (!(item instanceof OutputSchema schema) || !"llm_output".equals(schema.getType())) {
                continue;
            }
            Object payload = schema.getPayload();
            if (!(payload instanceof Map<?, ?> payloadMap)) {
                continue;
            }
            Object content = payloadMap.get("content");
            if (content == null || String.valueOf(content).isBlank()) {
                continue;
            }
            builder.append(content);
        }
        // CharSequence.isEmpty() is a Java 15 default method, API 35 on Android;
        // StringBuilder.length() == 0 is what that default method does.
        if (builder.length() == 0) {
            throw new IllegalStateException("aggregateLlmOutputContent() returned no value");
        }
        return builder.toString();
    }

    private static Map<String, Object> emptyAnswer() {
        return Map.of("output", "", "result_type", "answer");
    }
}
