/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.google.gson.reflect.TypeToken;
import com.openjiuwen.extensions.a2a.common.A2AAgentCardAdapter;
import com.openjiuwen.extensions.a2a.common.A2aConstants;
import com.openjiuwen.extensions.a2a.common.A2aMapUtils;
import com.openjiuwen.extensions.a2a.common.A2aSdkAgentCardFactory;
import com.openjiuwen.extensions.a2a.common.A2aUrlUtils;
import org.a2aproject.sdk.client.ClientEvent;
import org.a2aproject.sdk.client.MessageEvent;
import org.a2aproject.sdk.client.TaskEvent;
import org.a2aproject.sdk.client.TaskUpdateEvent;
import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.spec.Message;
import org.a2aproject.sdk.spec.Part;
import org.a2aproject.sdk.spec.Task;
import org.a2aproject.sdk.spec.TaskArtifactUpdateEvent;
import org.a2aproject.sdk.spec.TaskStatusUpdateEvent;
import org.a2aproject.sdk.spec.TextPart;
import org.a2aproject.sdk.spec.UpdateEvent;

import java.lang.reflect.Type;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Converts between openJiuwen map-based A2A payloads and {@code a2a-java-sdk} 1.0 spec types.
 */
public final class A2aClientSpecMapper {

    private static final Type MAP_TYPE = new TypeToken<Map<String, Object>>() {}.getType();

    private A2aClientSpecMapper() {
    }

    public static AgentCard toAgentCard(Map<String, Object> card) {
        if (card == null || card.isEmpty()) {
            throw new IllegalArgumentException("A2A agent card must not be empty");
        }
        String url = resolveUrl(card);
        return A2aSdkAgentCardFactory.buildJsonRpcCard(
                A2aMapUtils.stringOrDefault(card.get("name"), "unknown"),
                A2aMapUtils.stringOrDefault(card.get("description"), ""),
                A2aMapUtils.stringOrDefault(card.get("version"), A2aConstants.DEFAULT_VERSION),
                url,
                A2aMapUtils.stringList(card.get("default_input_modes")),
                A2aMapUtils.stringList(card.get("default_output_modes")),
                List.of(),
                null);
    }

    public static Map<String, Object> fromAgentCard(AgentCard card) {
        return A2aSdkAgentCardFactory.agentCardToMap(card);
    }

    public static boolean hasResolvableUrl(Map<String, Object> card) {
        if (card == null || card.isEmpty()) {
            return false;
        }
        try {
            resolveUrl(card);
            return true;
        } catch (IllegalArgumentException ignored) {
            return false;
        }
    }

    /**
     * Service base URL (scheme + host + port) derived from the resolved JSON-RPC endpoint in the card.
     */
    public static String resolveServiceBaseUrl(Map<String, Object> card) {
        return stripJsonRpcPath(resolveUrl(card));
    }

    public static Message toMessage(Map<String, Object> request) {
        if (request == null) {
            throw new IllegalArgumentException("A2A request must not be null");
        }
        Object messageNode = request.get("message");
        if (!(messageNode instanceof Map<?, ?> messageMap)) {
            throw new IllegalArgumentException("A2A request must contain a message map");
        }
        Map<String, Object> normalizedMessage = new LinkedHashMap<>(A2aMapUtils.stringifyKeys(messageMap));
        mergeRequestMetadataIntoMessage(request, normalizedMessage);
        return buildMessage(normalizedMessage);
    }

    /**
     * Backward-compatible merge for callers that still place metadata on the request root.
     * Message-level metadata wins on key conflicts.
     */
    private static void mergeRequestMetadataIntoMessage(
            Map<String, Object> request, Map<String, Object> messageMap) {
        if (!(request.get("metadata") instanceof Map<?, ?> requestMetadata)) {
            return;
        }
        Map<String, Object> merged = new LinkedHashMap<>(A2aMapUtils.stringifyKeys(requestMetadata));
        if (messageMap.get("metadata") instanceof Map<?, ?> messageMetadata) {
            merged.putAll(A2aMapUtils.stringifyKeys(messageMetadata));
        }
        messageMap.put("metadata", merged);
    }

    public static Map<String, Object> clientEventToMap(ClientEvent event) {
        if (event instanceof TaskEvent taskEvent) {
            return Map.of("task", specToMap(taskEvent.getTask()));
        }
        if (event instanceof MessageEvent messageEvent) {
            return Map.of("message", specToMap(messageEvent.getMessage()));
        }
        if (event instanceof TaskUpdateEvent taskUpdateEvent) {
            return taskUpdateEventToMap(taskUpdateEvent);
        }
        return Map.of();
    }

    public static String normalizeJsonRpcUrl(String url) {
        return A2aUrlUtils.normalizeJsonRpcUrl(url);
    }

    private static Map<String, Object> taskUpdateEventToMap(TaskUpdateEvent taskUpdateEvent) {
        UpdateEvent updateEvent = taskUpdateEvent.getUpdateEvent();
        Task task = taskUpdateEvent.getTask();
        if (updateEvent instanceof TaskStatusUpdateEvent statusUpdate) {
            Map<String, Object> statusUpdateMap = new LinkedHashMap<>();
            if (task != null) {
                statusUpdateMap.put("task_id", task.id());
                statusUpdateMap.put("context_id", task.contextId());
            }
            statusUpdateMap.put("status", specToMap(statusUpdate.status()));
            statusUpdateMap.put("final", statusUpdate.isFinal());
            if (statusUpdate.metadata() != null && !statusUpdate.metadata().isEmpty()) {
                statusUpdateMap.put("metadata", statusUpdate.metadata());
            }
            Map<String, Object> payload = new LinkedHashMap<>();
            payload.put("status_update", statusUpdateMap);
            // Keep status_update (with prompt message) even when the SDK marks the event final;
            // previously only the terminal task map was returned and merger lost INPUT_REQUIRED text.
            if (statusUpdate.isFinal() && task != null) {
                payload.put("task", specToMap(task));
            }
            return payload;
        }
        if (updateEvent instanceof TaskArtifactUpdateEvent artifactUpdate) {
            Map<String, Object> artifactUpdateMap = new LinkedHashMap<>();
            if (task != null) {
                artifactUpdateMap.put("task_id", task.id());
                artifactUpdateMap.put("context_id", task.contextId());
            }
            if (artifactUpdate.artifact() != null) {
                artifactUpdateMap.put("artifact", specToMap(artifactUpdate.artifact()));
            }
            artifactUpdateMap.put("final", Boolean.TRUE.equals(artifactUpdate.lastChunk()));
            if (artifactUpdate.metadata() != null && !artifactUpdate.metadata().isEmpty()) {
                artifactUpdateMap.put("metadata", artifactUpdate.metadata());
            }
            return Map.of("artifact_update", artifactUpdateMap);
        }
        if (task != null) {
            return Map.of("task", specToMap(task));
        }
        return Map.of();
    }

    private static Map<String, Object> specToMap(Object specObject) {
        if (specObject == null) {
            return Map.of();
        }
        try {
            return JsonUtil.fromJson(JsonUtil.toJson(specObject), MAP_TYPE);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to convert A2A spec object to map", e);
        }
    }

    private static Message buildMessage(Map<String, Object> messageMap) {
        Message.Builder builder = Message.builder();
        Object messageId = messageMap.get("message_id");
        if (messageId != null) {
            builder.messageId(String.valueOf(messageId));
        }
        builder.role(parseRole(messageMap.get("role")));
        Object contextId = messageMap.get("context_id");
        if (contextId != null) {
            builder.contextId(String.valueOf(contextId));
        }
        Object taskId = messageMap.get("task_id");
        if (taskId != null) {
            builder.taskId(String.valueOf(taskId));
        }
        builder.parts(parseParts(messageMap.get("parts")));
        if (messageMap.get("metadata") instanceof Map<?, ?> metadataMap) {
            builder.metadata(A2aMapUtils.stringifyKeys(metadataMap));
        }
        return builder.build();
    }

    private static Message.Role parseRole(Object roleValue) {
        if (roleValue == null) {
            return Message.Role.ROLE_USER;
        }
        return switch (String.valueOf(roleValue).toUpperCase()) {
            case "ROLE_AGENT", "AGENT" -> Message.Role.ROLE_AGENT;
            default -> Message.Role.ROLE_USER;
        };
    }

    private static List<Part<?>> parseParts(Object rawParts) {
        if (!(rawParts instanceof List<?> parts)) {
            return List.of();
        }
        List<Part<?>> result = new ArrayList<>();
        for (Object part : parts) {
            if (!(part instanceof Map<?, ?> partMap)) {
                continue;
            }
            Map<String, Object> normalized = A2aMapUtils.stringifyKeys(partMap);
            Object text = normalized.get("text");
            if (text != null) {
                result.add(new TextPart(String.valueOf(text), null));
            }
        }
        return result;
    }

    private static String resolveUrl(Map<String, Object> card) {
        Object directUrl = card.get("url");
        if (directUrl != null && !String.valueOf(directUrl).isBlank()) {
            return A2aUrlUtils.normalizeJsonRpcUrl(String.valueOf(directUrl));
        }
        Object interfaces = card.get("supported_interfaces");
        if (interfaces instanceof List<?> interfaceList) {
            for (Object item : interfaceList) {
                if (item instanceof A2AAgentCardAdapter.SupportedInterface supportedInterface) {
                    if (supportedInterface.url() != null && !supportedInterface.url().isBlank()) {
                        return A2aUrlUtils.normalizeJsonRpcUrl(supportedInterface.url());
                    }
                }
                if (item instanceof Map<?, ?> interfaceMap) {
                    Map<String, Object> normalized = A2aMapUtils.stringifyKeys(interfaceMap);
                    Object url = normalized.get("url");
                    if (url != null && !String.valueOf(url).isBlank()) {
                        return A2aUrlUtils.normalizeJsonRpcUrl(String.valueOf(url));
                    }
                }
            }
        }
        throw new IllegalArgumentException("A2A agent card must contain a service url");
    }

    private static String stripJsonRpcPath(String jsonRpcUrl) {
        String normalized = jsonRpcUrl.endsWith("/") ? jsonRpcUrl.substring(0, jsonRpcUrl.length() - 1) : jsonRpcUrl;
        if (normalized.endsWith(A2aConstants.JSON_RPC_PATH)) {
            return normalized.substring(0, normalized.length() - A2aConstants.JSON_RPC_PATH.length());
        }
        return normalized;
    }
}
