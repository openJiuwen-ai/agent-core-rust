/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.stream;

import com.openjiuwen.core.session.stream.StreamSchema;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;

/**
 * Fine-grained lifecycle event emitted during agent streaming execution.
 */
public final class AgentStreamEvent implements StreamSchema {

    private final AgentStreamEventType type;
    private final String replyId;
    private final Map<String, Object> payload;

    public AgentStreamEvent(AgentStreamEventType type, String replyId, Map<String, Object> payload) {
        this.type = type;
        this.replyId = replyId;
        this.payload = payload;
    }

    /**
     * Jackson creator for the rust bridge: wire event map is
     * {@code {type: <enum name>, reply_id, payload}} — SNAKE_CASE maps
     * {@code reply_id} to {@code replyId}, the enum binds by name, and a
     * missing {@code reply_id} (rust {@code Option}) becomes {@code null}.
     * Replaces the hand-written {@code fromMap} dispatch (class-3 unification).
     */
    @com.fasterxml.jackson.annotation.JsonCreator
    static AgentStreamEvent fromWire(
            @com.fasterxml.jackson.annotation.JsonProperty("type") AgentStreamEventType type,
            @com.fasterxml.jackson.annotation.JsonProperty("reply_id") String replyId,
            @com.fasterxml.jackson.annotation.JsonProperty("payload") Map<String, Object> payload) {
        if (type == null) {
            throw new IllegalArgumentException("type is required");
        }
        return new AgentStreamEvent(type, replyId, payload != null ? payload : Map.of());
    }

    public AgentStreamEventType getType() {
        return type;
    }

    public String getReplyId() {
        return replyId;
    }

    public Map<String, Object> getPayload() {
        return payload;
    }

    /**
     * Payload-derived accessor (text block deltas). Not a wire property —
     * {@code @JsonIgnore} so Jackson does not emit a top-level {@code "text"}
     * key alongside {@code payload.text} (same as {@code DataFrame.getType()}).
     */
    @com.fasterxml.jackson.annotation.JsonIgnore
    public String getText() {
        Object text = payload.get("text");
        if (text == null) {
            throw new IllegalStateException("getText() returned no value");
        }
        return String.valueOf(text);
    }

    public static AgentStreamEvent agentStart(String replyId) {
        return new AgentStreamEvent(AgentStreamEventType.AGENT_START, replyId, Map.of());
    }

    public static AgentStreamEvent agentEnd(String replyId) {
        return new AgentStreamEvent(AgentStreamEventType.AGENT_END, replyId, Map.of());
    }

    public static AgentStreamEvent agentResult(String replyId, Map<String, Object> result) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("result", result != null ? result : Map.of());
        return new AgentStreamEvent(AgentStreamEventType.AGENT_RESULT, replyId, payload);
    }

    public static AgentStreamEvent modelCallStart(String replyId) {
        return new AgentStreamEvent(AgentStreamEventType.MODEL_CALL_START, replyId, Map.of());
    }

    public static AgentStreamEvent modelCallEnd(String replyId, Map<String, Object> usage) {
        Map<String, Object> payload = new LinkedHashMap<>();
        if (usage != null && !usage.isEmpty()) {
            payload.put("usage", usage);
        }
        return new AgentStreamEvent(AgentStreamEventType.MODEL_CALL_END, replyId, payload);
    }

    public static AgentStreamEvent textBlockStart(String replyId, String blockId) {
        return new AgentStreamEvent(
                AgentStreamEventType.TEXT_BLOCK_START,
                replyId,
                Map.of("block_id", blockId != null ? blockId : "text"));
    }

    public static AgentStreamEvent textBlockDelta(String replyId, String blockId, String text) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("block_id", blockId != null ? blockId : "text");
        payload.put("text", text != null ? text : "");
        return new AgentStreamEvent(AgentStreamEventType.TEXT_BLOCK_DELTA, replyId, payload);
    }

    public static AgentStreamEvent textBlockEnd(String replyId, String blockId) {
        return new AgentStreamEvent(
                AgentStreamEventType.TEXT_BLOCK_END,
                replyId,
                Map.of("block_id", blockId != null ? blockId : "text"));
    }

    public static AgentStreamEvent toolCallStart(String replyId, String toolCallId, String toolName) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("tool_call_id", toolCallId);
        payload.put("tool_name", toolName);
        return new AgentStreamEvent(AgentStreamEventType.TOOL_CALL_START, replyId, payload);
    }

    public static AgentStreamEvent toolCallEnd(String replyId, String toolCallId, String toolName) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("tool_call_id", toolCallId);
        payload.put("tool_name", toolName);
        return new AgentStreamEvent(AgentStreamEventType.TOOL_CALL_END, replyId, payload);
    }

    public static AgentStreamEvent toolResultStart(String replyId, String toolCallId, String toolName) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("tool_call_id", toolCallId);
        payload.put("tool_name", toolName);
        return new AgentStreamEvent(AgentStreamEventType.TOOL_RESULT_START, replyId, payload);
    }

    public static AgentStreamEvent toolResultTextDelta(
            String replyId, String toolCallId, String toolName, String text) {
        return toolResultTextDelta(replyId, toolCallId, toolName, text, null, null);
    }

    public static AgentStreamEvent toolResultTextDelta(
            String replyId, String toolCallId, String toolName, String text, String displayStyle) {
        return toolResultTextDelta(replyId, toolCallId, toolName, text, displayStyle, null);
    }

    public static AgentStreamEvent toolResultTextDelta(
            String replyId,
            String toolCallId,
            String toolName,
            String text,
            String displayStyle,
            Integer status) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("tool_call_id", toolCallId);
        payload.put("tool_name", toolName);
        payload.put("text", text != null ? text : "");
        if (displayStyle != null && !displayStyle.isBlank()) {
            payload.put("display_style", displayStyle);
        }
        if (status != null) {
            payload.put("status", status);
        }
        return new AgentStreamEvent(AgentStreamEventType.TOOL_RESULT_TEXT_DELTA, replyId, payload);
    }

    public static AgentStreamEvent toolResultEnd(
            String replyId, String toolCallId, String toolName, String state) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("tool_call_id", toolCallId);
        payload.put("tool_name", toolName);
        payload.put("state", state != null ? state : "success");
        return new AgentStreamEvent(AgentStreamEventType.TOOL_RESULT_END, replyId, payload);
    }

    @SuppressWarnings("unchecked")
    public static AgentStreamEvent fromMap(Map<String, Object> data) {
        if (data == null) {
            throw new IllegalArgumentException("data is null");
        }
        Object typeValue = data.get("type");
        if (typeValue == null) {
            throw new IllegalArgumentException("type is required");
        }
        AgentStreamEventType type = typeValue instanceof AgentStreamEventType eventType
                ? eventType
                : AgentStreamEventType.valueOf(String.valueOf(typeValue));
        String replyId = data.get("reply_id") != null ? String.valueOf(data.get("reply_id")) : null;
        Object payloadValue = data.get("payload");
        Map<String, Object> payload = payloadValue instanceof Map<?, ?> map
                ? stringifyKeys(map)
                : Map.of();
        return new AgentStreamEvent(type, replyId, payload);
    }

    public Map<String, Object> toMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("type", type.name());
        if (replyId != null) {
            map.put("reply_id", replyId);
        }
        map.put("payload", payload);
        return map;
    }

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            result.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        return result;
    }

    @Override
    public boolean equals(Object o) {
        if (this == o) {
            return true;
        }
        if (!(o instanceof AgentStreamEvent that)) {
            return false;
        }
        return type == that.type && Objects.equals(replyId, that.replyId) && Objects.equals(payload, that.payload);
    }

    @Override
    public int hashCode() {
        return Objects.hash(type, replyId, payload);
    }

    @Override
    public String toString() {
        return "AgentStreamEvent{type=" + type + ", replyId=" + replyId + ", payload=" + payload + '}';
    }
}
