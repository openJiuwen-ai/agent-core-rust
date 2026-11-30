package com.openjiuwen.core.context;

import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.context.processor.ContextProcessor;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Calls a Java {@link ContextProcessor} from the Rust context pipeline.
 *
 * <p>The live Rust context stays on the Rust side. The callback receives a
 * {@link RailModelContext} snapshot, so {@code getMessages} does not re-enter
 * the JNI context lock held by {@code addMessages}.
 */
public final class JavaContextProcessorHost {
    private static final ObjectMapper MAPPER = BridgeMappers.SNAKE.copy()
            .configure(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false);

    private JavaContextProcessorHost() {
    }

    static Object configArgument(String configJson) {
        if (configJson == null || configJson.isBlank() || "null".equals(configJson)) {
            return Map.of();
        }
        try {
            return MAPPER.readValue(configJson, Map.class);
        } catch (JsonProcessingException error) {
            return configJson;
        }
    }

    public static ContextProcessor instantiate(String processorType, String configJson) {
        return ContextEngine.instantiateProcessor(processorType, configJson);
    }

    public static boolean triggerAddMessages(
            ContextProcessor processor,
            String existingJson,
            String batchJson,
            String sessionId,
            String contextId) {
        if (processor == null) {
            return false;
        }
        return processor.triggerAddMessages(snapshot(existingJson, sessionId, contextId), messages(batchJson));
    }

    public static String onAddMessages(
            ContextProcessor processor,
            String existingJson,
            String batchJson,
            String sessionId,
            String contextId) {
        RailModelContext context = snapshot(existingJson, sessionId, contextId);
        List<BaseMessage> batch = messages(batchJson);
        ContextProcessor.ProcessResult result = processor.onAddMessages(context, batch);
        return reply(result, batch, context);
    }

    public static boolean triggerGetContextWindow(
            ContextProcessor processor,
            String existingJson,
            String windowJson,
            String sessionId,
            String contextId) {
        if (processor == null) {
            return false;
        }
        return processor.triggerGetContextWindow(
                snapshot(existingJson, sessionId, contextId), window(windowJson));
    }

    public static String onGetContextWindow(
            ContextProcessor processor,
            String existingJson,
            String windowJson,
            String sessionId,
            String contextId) {
        RailModelContext context = snapshot(existingJson, sessionId, contextId);
        ContextWindow current = window(windowJson);
        ContextProcessor.ProcessResult result = processor.onGetContextWindow(context, current);
        return reply(result, List.of(), context);
    }

    private static String reply(
            ContextProcessor.ProcessResult result,
            List<BaseMessage> batch,
            RailModelContext context) {
        Map<String, Object> payload = new LinkedHashMap<>();
        List<BaseMessage> returned = result == null || result.messages() == null ? batch : result.messages();
        payload.put("passthrough", result == null || result.messages() == batch);
        payload.put("messages", returned);
        if (context.isMutated()) {
            payload.put("context_messages", context.snapshot());
        }
        if (result != null && result.contextWindow() != null) {
            payload.put("context_window", result.contextWindow());
        }
        try {
            return MAPPER.writeValueAsString(payload);
        } catch (JsonProcessingException error) {
            throw new IllegalStateException("序列化 ContextProcessor 结果失败", error);
        }
    }

    private static RailModelContext snapshot(String existingJson, String sessionId, String contextId) {
        return new RailModelContext(messages(existingJson), sessionId, contextId);
    }

    private static ContextWindow window(String windowJson) {
        if (windowJson == null || windowJson.isBlank() || "null".equals(windowJson)) {
            return new ContextWindow();
        }
        try {
            JsonNode root = MAPPER.readTree(windowJson);
            ContextWindow window = MAPPER.treeToValue(root, ContextWindow.class);
            if (window == null) {
                window = new ContextWindow();
            }
            window.setSystemMessages(messagesFromNode(root.get("system_messages")));
            window.setContextMessages(messagesFromNode(root.get("context_messages")));
            return window;
        } catch (JsonProcessingException error) {
            throw new IllegalStateException("解析上下文窗口失败: " + error.getMessage(), error);
        }
    }

    private static List<BaseMessage> messages(String json) {
        if (json == null || json.isBlank() || "null".equals(json)) {
            return new ArrayList<>();
        }
        try {
            return messagesFromNode(MAPPER.readTree(json));
        } catch (JsonProcessingException error) {
            throw new IllegalStateException("解析上下文消息失败: " + error.getMessage(), error);
        }
    }

    private static List<BaseMessage> messagesFromNode(JsonNode root) throws JsonProcessingException {
        List<BaseMessage> messages = new ArrayList<>();
        if (root == null || !root.isArray()) {
            return messages;
        }
        for (JsonNode node : root) {
            if (node == null || node.isNull()) {
                messages.add(null);
                continue;
            }
            String role = node.path("role").asText("");
            messages.add(MAPPER.treeToValue(node, classForRole(role)));
        }
        return messages;
    }

    private static Class<? extends BaseMessage> classForRole(String role) {
        if (role == null) {
            return BaseMessage.class;
        }
        return switch (role) {
            case "tool" -> ToolMessage.class;
            case "assistant" -> AssistantMessage.class;
            case "user" -> UserMessage.class;
            case "system" -> SystemMessage.class;
            default -> BaseMessage.class;
        };
    }
}
