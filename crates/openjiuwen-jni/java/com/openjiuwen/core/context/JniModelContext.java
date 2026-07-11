/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.jni.JniContextEngine;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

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
        List<BaseMessage> all = fromJsonList(json, BaseMessage.class);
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
        return fromJsonList(json, BaseMessage.class);
    }

    @Override
    public void clearMessages(boolean withHistory) {
        JniContextEngine.nativeContextClearMessages(contextHandle, withHistory);
    }

    @Override
    public List<BaseMessage> addMessages(List<BaseMessage> messages) {
        String json = JniContextEngine.nativeContextAddMessages(contextHandle, toJson(messages));
        return fromJsonList(json, BaseMessage.class);
    }

    @Override
    public ContextWindow getContextWindow(
            List<BaseMessage> systemMessages,
            List<ToolInfo> tools,
            Integer windowSize,
            Integer dialogueRound,
            Map<String, Object> kwargs) {
        String json = JniContextEngine.nativeContextGetContextWindow(
                contextHandle,
                toJson(systemMessages),
                toJson(tools),
                toJson(windowSize),
                toJson(dialogueRound),
                toJson(kwargs != null ? kwargs : Map.of()));
        try {
            return MAPPER.readValue(json, ContextWindow.class);
        } catch (Exception e) {
            throw new RuntimeException("JniModelContext.getContextWindow deserialize failed: " + e.getMessage(), e);
        }
    }

    @Override
    public ContextStats statistic() {
        String json = JniContextEngine.nativeContextStatistic(contextHandle);
        try {
            return MAPPER.readValue(json, ContextStats.class);
        } catch (Exception e) {
            throw new RuntimeException("JniModelContext.statistic deserialize failed: " + e.getMessage(), e);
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

    // --- JSON helpers ---

    private static String toJson(Object value) {
        try {
            return value != null ? MAPPER.writeValueAsString(value) : "null";
        } catch (Exception e) {
            throw new RuntimeException("JniModelContext serialize failed: " + e.getMessage(), e);
        }
    }

    private static <T> List<T> fromJsonList(String json, Class<T> elementClass) {
        try {
            return MAPPER.readValue(json,
                    MAPPER.getTypeFactory().constructCollectionType(List.class, elementClass));
        } catch (Exception e) {
            // Include the raw JSON so the underlying Rust error envelope (code/message)
            // is visible: 120301 = unknown context handle, 120303 = invalid messages
            // json, 120302 = serialize error. Truncate to keep logs readable.
            String snippet = json == null ? "null" : json;
            if (snippet.length() > 400) {
                snippet = snippet.substring(0, 400) + "...(truncated)";
            }
            throw new RuntimeException("JniModelContext deserialize list failed: " + e.getMessage()
                    + " [raw=" + snippet + "]", e);
        }
    }
}
