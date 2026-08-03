/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.google.gson.reflect.TypeToken;
import com.openjiuwen.extensions.a2a.common.A2ATransformer;
import com.openjiuwen.extensions.a2a.common.A2aMapUtils;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.spec.Message;
import org.a2aproject.sdk.spec.Part;
import org.a2aproject.sdk.spec.TextPart;

import java.lang.reflect.Type;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Converts between SDK {@link Message} and openJiuwen map payloads.
 */
public final class ServerMessageConvertUtil {

    private static final Type MAP_TYPE = new TypeToken<Map<String, Object>>() {}.getType();

    private ServerMessageConvertUtil() {
    }

    /**
     * Wire-shaped map of an inbound SDK {@link Message} (ids / metadata / parts), used for
     * {@code [A2A-MSG]} assembled inbound tracing.
     */
    public static Map<String, Object> messageToWireMap(Message message) {
        Map<String, Object> a2aMessage = new LinkedHashMap<>();
        if (message == null) {
            return a2aMessage;
        }
        if (message.role() != null) {
            a2aMessage.put("role", message.role().name());
        }
        if (message.messageId() != null) {
            a2aMessage.put("message_id", message.messageId());
        }
        if (message.contextId() != null) {
            a2aMessage.put("context_id", message.contextId());
        }
        if (message.taskId() != null) {
            a2aMessage.put("task_id", message.taskId());
        }
        if (message.metadata() != null) {
            a2aMessage.put("metadata", message.metadata());
        }
        a2aMessage.put("parts", partsToMaps(message.parts()));
        return a2aMessage;
    }

    public static Map<String, Object> messageToInputs(Message message) {
        if (message == null) {
            return new LinkedHashMap<>();
        }
        Map<String, Object> a2aMessage = messageToWireMap(message);
        Map<String, Object> inputs = A2ATransformer.fromA2aMessage(a2aMessage);
        String directQuery = extractQueryFromParts(message.parts());
        if (!inputs.containsKey("query") && directQuery != null) {
            inputs.put("query", directQuery);
        }
        if (!inputs.containsKey("query") && message.metadata() != null) {
            Object query = message.metadata().get("query");
            if (query == null) {
                query = message.metadata().get("question");
            }
            if (query != null && !String.valueOf(query).isBlank()) {
                inputs.put("query", String.valueOf(query));
            }
        }
        return inputs;
    }

    public static Message resultToMessage(Map<String, Object> result, String taskId, String contextId) {
        Message.Builder builder = Message.builder()
                .role(Message.Role.ROLE_AGENT)
                .parts(resultToParts(result))
                .taskId(taskId)
                .contextId(contextId);
        if (result.get("metadata") instanceof Map<?, ?> metadata) {
            Map<String, Object> metadataMap = new LinkedHashMap<>();
            for (Map.Entry<?, ?> entry : metadata.entrySet()) {
                metadataMap.put(String.valueOf(entry.getKey()), entry.getValue());
            }
            builder.metadata(metadataMap);
        }
        return builder.build();
    }

    public static List<Part<?>> resultToParts(Map<String, Object> result) {
        Object artifacts = result.get("artifacts");
        if (artifacts instanceof List<?> artifactList) {
            List<Part<?>> parts = new ArrayList<>();
            for (Object artifact : artifactList) {
                if (artifact instanceof Map<?, ?> artifactMap) {
                    parts.addAll(partsFromMaps(A2aMapUtils.stringifyKeys(artifactMap).get("parts")));
                }
            }
            if (!parts.isEmpty()) {
                return parts;
            }
        }
        Object response = result.get("response");
        if (response == null) {
            response = result.get("output");
        }
        if (response != null) {
            return List.of(new TextPart(String.valueOf(response), null));
        }
        return List.of(new TextPart("", null));
    }

    private static String extractQueryFromParts(List<Part<?>> parts) {
        if (parts == null || parts.isEmpty()) {
            return null;
        }
        StringBuilder builder = new StringBuilder();
        for (Part<?> part : parts) {
            String text = extractPartText(part);
            if (text != null && !text.isBlank()) {
                if (!builder.isEmpty()) {
                    builder.append('\n');
                }
                builder.append(text);
            }
        }
        return builder.isEmpty() ? null : builder.toString();
    }

    private static List<Map<String, Object>> partsToMaps(List<Part<?>> parts) {
        if (parts == null || parts.isEmpty()) {
            return List.of();
        }
        List<Map<String, Object>> result = new ArrayList<>();
        for (Part<?> part : parts) {
            String text = extractPartText(part);
            if (text != null && !text.isBlank()) {
                result.add(Map.of("text", text));
            }
        }
        return result;
    }

    private static String extractPartText(Part<?> part) {
        if (part instanceof TextPart textPart) {
            return textPart.text();
        }
        if (part == null) {
            return null;
        }
        try {
            @SuppressWarnings("unchecked")
            Map<String, Object> asMap = JsonUtil.fromJson(JsonUtil.toJson(part), MAP_TYPE);
            Object text = asMap.get("text");
            return text != null ? String.valueOf(text) : null;
        } catch (Exception ignored) {
            return null;
        }
    }

    @SuppressWarnings("unchecked")
    private static List<Part<?>> partsFromMaps(Object rawParts) {
        if (!(rawParts instanceof List<?> parts)) {
            return List.of();
        }
        List<Part<?>> result = new ArrayList<>();
        for (Object part : parts) {
            if (part instanceof Map<?, ?> partMap) {
                Object text = A2aMapUtils.stringifyKeys(partMap).get("text");
                if (text != null) {
                    result.add(new TextPart(String.valueOf(text), null));
                }
            }
        }
        return result;
    }
}
