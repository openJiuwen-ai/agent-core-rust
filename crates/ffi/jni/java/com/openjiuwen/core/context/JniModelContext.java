/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.jni.JniContextEngine;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Concrete {@link ModelContext} backed by a Rust {@code ModelContext} via JNI.
 *
 * <p>Holds the context key returned by {@code JniContextEngine.nativeCreateContext}
 * (the Rust side keeps the {@code Arc<Mutex<ModelContext>>} in a global registry
 * under that key). Each of the 12 abstract {@link ModelContext} methods delegates
 * to a {@code nativeContext*} method that round-trips JSON across the boundary.
 * No behavioral logic lives here (core rule: Rust implements behavior, Java is a
 * thin delegation glue layer).
 *
 * <p>The mapper is SNAKE_CASE (Rust serde) with unknown-property tolerance: the
 * Rust {@code BaseMessage}/{@code ContextWindow}/{@code ContextStats} carry a
 * few fields the Java mirrors don't (e.g. {@code tool_calls}), which must be
 * ignored rather than rejected on the way back.
 */
public class JniModelContext extends ModelContext {

    private static final ObjectMapper MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE)
            .configure(com.fasterxml.jackson.databind.DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false);

    private final String contextHandle;

    public JniModelContext(String contextHandle) {
        this.contextHandle = contextHandle;
    }

    public String getContextHandle() {
        return contextHandle;
    }

    @Override
    public int size() {
        return JniContextEngine.nativeContextSize(contextHandle);
    }

    @Override
    public List<BaseMessage> getMessages(Integer size, boolean withHistory) {
        String json = JniContextEngine.nativeContextGetMessages(contextHandle);
        List<BaseMessage> all = fromJsonMessages(json);
        if (size == null || size >= all.size()) {
            return all;
        }
        // Recent-N in original (chronological) order.
        int from = all.size() - size;
        return new ArrayList<>(all.subList(from, all.size()));
    }

    @Override
    public void setMessages(List<BaseMessage> messages, boolean withHistory) {
        JniContextEngine.nativeContextSetMessages(contextHandle, toJson(messages));
    }

    @Override
    public List<BaseMessage> popMessages(int size, boolean withHistory) {
        String json = JniContextEngine.nativeContextPopMessages(contextHandle, size, withHistory);
        return fromJsonMessages(json);
    }

    @Override
    public void clearMessages(boolean withHistory) {
        JniContextEngine.nativeContextClearMessages(contextHandle, withHistory);
    }

    @Override
    public List<BaseMessage> addMessages(List<BaseMessage> messages) {
        String json = JniContextEngine.nativeContextAddMessages(contextHandle, toJson(messages));
        return fromJsonMessages(json);
    }

    @Override
    public ContextWindow getContextWindow(
            List<BaseMessage> systemMessages,
            List<ToolInfo> tools,
            Integer windowSize,
            Integer dialogueRound,
            Map<String, Object> kwargs) {
        String json = JniContextEngine.nativeContextGetContextWindow(new Object[] {
                contextHandle,
                toJson(systemMessages),
                toJson(tools),
                toJson(windowSize),
                toJson(dialogueRound),
                toJson(kwargs != null ? kwargs : Map.of())});
        try {
            ContextWindow window = MAPPER.readValue(json, ContextWindow.class);
            // readValue deserializes contextMessages into a plain List<BaseMessage>
            // and silently drops tool_calls: Rust's BaseMessage carries tool_calls
            // but the Java BaseMessage mirror does not, so the field is treated as
            // an unknown property and ignored. restoreMessageSubtypes cannot
            // recover it afterwards -- the data is already gone. Re-read the
            // system/context messages from the raw JSON tree as Maps and
            // convertValue to the role subtype (same pattern as fromJsonMessages)
            // so assistant tool_calls survive the JNI round-trip. Without this,
            // RUST mode's LLM cannot see the prior navi tool_call on resume and
            // re-invokes navi until the 120s remote-delegation timeout fires.
            com.fasterxml.jackson.databind.JsonNode root = MAPPER.readTree(json);
            window.setSystemMessages(restoreMessagesFromNode(root.get("system_messages")));
            window.setContextMessages(restoreMessagesFromNode(root.get("context_messages")));
            return window;
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniModelContext.getContextWindow deserialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    @Override
    public ContextStats statistic() {
        String json = JniContextEngine.nativeContextStatistic(contextHandle);
        try {
            return MAPPER.readValue(json, ContextStats.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniModelContext.statistic deserialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    @Override
    public String sessionId() {
        return JniContextEngine.nativeContextSessionId(contextHandle);
    }

    @Override
    public String contextId() {
        return JniContextEngine.nativeContextContextId(contextHandle);
    }

    @Override
    public TokenCounter tokenCounter() {
        // The Java TokenCounter object cannot cross to Rust; the Rust context
        // degrades token stats to 0 (matches Java tokenCounter == null).
        return null;
    }

    @Override
    public Tool reloaderTool() {
        // Reloader tool is constructed inside the Rust controller path; not
        // surfaced back to Java.
        return null;
    }

    @Override
    public String compressContext(List<String> processorTypes, Map<String, Object> kwargs) {
        // Delegate to the Rust compression-processor pipeline
        // (ContextEngine.compress_context on the bound ModelContext). The base
        // class raises UnsupportedOperationException; the Rust impl actually
        // runs compression processors, so override to surface it.
        return JniContextEngine.compress(contextHandle, processorTypes, kwargs);
    }

    // --- JSON helpers ---

    private static String toJson(Object value) {
        try {
            return value != null ? MAPPER.writeValueAsString(value) : "null";
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniModelContext serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    private static <T> List<T> fromJsonList(String json, Class<T> elementClass) {
        try {
            return MAPPER.readValue(json,
                    MAPPER.getTypeFactory().constructCollectionType(List.class, elementClass));
        } catch (JsonProcessingException e) {
            // Include the raw JSON so the underlying Rust error envelope (code/message)
            // is visible: 120301 = unknown context handle, 120303 = invalid messages
            // json, 120302 = serialize error. Truncate to keep logs readable.
            String snippet = json == null ? "null" : json;
            if (snippet.length() > 400) {
                snippet = snippet.substring(0, 400) + "...(truncated)";
            }
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniModelContext deserialize list failed: " + e.getMessage() + " [raw=" + snippet + "]", null, e, java.util.Map.of());
        }
    }

    /**
     * Deserialize a JSON message array restoring the concrete message subtype
     * (SystemMessage/UserMessage/AssistantMessage/ToolMessage) based on each
     * element's {@code role}. Rust stores all messages as flat BaseMessage JSON;
     * Java callers (e.g. cockpit matcher/react tests) assert the typed subtypes,
     * so the JNI boundary restores them -- same adaptation pattern as ToolCall
     * restore in JniTaskManager.
     */
    private static List<BaseMessage> fromJsonMessages(String json) {
        try {
            List<Map<String, Object>> raw = MAPPER.readValue(json,
                    MAPPER.getTypeFactory().constructCollectionType(List.class, Map.class));
            List<BaseMessage> result = new ArrayList<>(raw.size());
            for (Map<String, Object> map : raw) {
                Object roleObj = map.get("role");
                String role = roleObj == null ? null : String.valueOf(roleObj);
                result.add(MAPPER.convertValue(map, messageSubtypeFor(role)));
            }
            return result;
        } catch (JsonProcessingException e) {
            String snippet = json == null ? "null" : json;
            if (snippet.length() > 400) {
                snippet = snippet.substring(0, 400) + "...(truncated)";
            }
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniModelContext deserialize messages failed: " + e.getMessage() + " [raw=" + snippet + "]", null, e, java.util.Map.of());
        }
    }

    /**
     * 按消息 role 选择要反序列化的具体消息类型。
     *
     * @param role 消息 role，可为 null
     * @return 对应的消息类型；role 为 null 或无法识别时返回 {@link BaseMessage}
     */
    private static Class<? extends BaseMessage> messageSubtypeFor(String role) {
        if (role == null) {
            return BaseMessage.class;
        }
        return switch (role) {
            case "system" -> SystemMessage.class;
            case "user" -> UserMessage.class;
            case "assistant" -> AssistantMessage.class;
            case "tool" -> ToolMessage.class;
            default -> BaseMessage.class;
        };
    }

    /**
     * Restores concrete message subtypes for messages that Jackson materialized
     * as the declared {@link BaseMessage} element type (e.g. inside a
     * {@link ContextWindow}'s {@code List<BaseMessage>} fields). Peeks each
     * message's role and re-marshals to the matching subtype.
     */
    private static List<BaseMessage> restoreMessageSubtypes(List<BaseMessage> messages) {
        if (messages == null || messages.isEmpty()) {
            return messages;
        }
        List<BaseMessage> result = new ArrayList<>(messages.size());
        for (BaseMessage msg : messages) {
            if (msg == null) {
                result.add(null);
                continue;
            }
            Class<? extends BaseMessage> target = messageSubtypeFor(msg.getRole());
            if (target == BaseMessage.class || target.isInstance(msg)) {
                result.add(msg);
            } else {
                result.add(MAPPER.convertValue(msg, target));
            }
        }
        return result;
    }

    /**
     * Re-hydrate a messages JSON array into concrete subtypes while preserving
     * fields the Java {@link BaseMessage} mirror lacks (notably {@code tool_calls}
     * and {@code tool_call_id}, which Rust's {@code BaseMessage} carries). Each
     * element is read as a {@code Map} first -- so no field is dropped by a static
     * {@code BaseMessage} deserialization -- and then {@code convertValue}-ed to
     * the role subtype. Identical to {@link #fromJsonMessages(String)} but
     * operating on a {@link com.fasterxml.jackson.databind.JsonNode} subtree.
     */
    @SuppressWarnings("unchecked")
    private static List<BaseMessage> restoreMessagesFromNode(com.fasterxml.jackson.databind.JsonNode node) {
        if (node == null || node.isNull() || !node.isArray()) {
            return new ArrayList<>();
        }
        List<BaseMessage> result = new ArrayList<>(node.size());
        for (com.fasterxml.jackson.databind.JsonNode element : node) {
            if (element == null || element.isNull()) {
                result.add(null);
                continue;
            }
            Map<String, Object> map = MAPPER.convertValue(element, Map.class);
            Object roleObj = map.get("role");
            String role = roleObj == null ? null : String.valueOf(roleObj);
            result.add(MAPPER.convertValue(map, messageSubtypeFor(role)));
        }
        return result;
    }
}
