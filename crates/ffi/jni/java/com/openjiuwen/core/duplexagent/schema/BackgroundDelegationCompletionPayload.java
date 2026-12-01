/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.controller.schema.Task;

import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Payload for a remote delegation that completed after an in-flight placeholder was committed.
 */
public final class BackgroundDelegationCompletionPayload {

    private final String callId;
    private final String toolName;
    private final String userQuery;
    private final String hostTaskId;
    private final String a2aTaskId;
    private final Object toolResult;
    private final String resultType;
    private final boolean hadPlaceholder;

    private BackgroundDelegationCompletionPayload(Builder builder) {
        this.callId = builder.callId;
        this.toolName = builder.toolName;
        this.userQuery = builder.userQuery;
        this.hostTaskId = builder.hostTaskId;
        this.a2aTaskId = builder.a2aTaskId;
        this.toolResult = builder.toolResult;
        this.resultType = builder.resultType;
        this.hadPlaceholder = builder.hadPlaceholder;
    }

    public String getCallId() {
        return callId;
    }

    public String getToolName() {
        return toolName;
    }

    public String getUserQuery() {
        return userQuery;
    }

    public String getHostTaskId() {
        return hostTaskId;
    }

    public String getA2aTaskId() {
        return a2aTaskId;
    }

    public Object getToolResult() {
        return toolResult;
    }

    public String getResultType() {
        return resultType;
    }

    public boolean isHadPlaceholder() {
        return hadPlaceholder;
    }

    public Map<String, Object> toMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("call_id", callId);
        map.put("tool_name", toolName);
        map.put("user_query", userQuery);
        map.put("host_task_id", hostTaskId);
        if (a2aTaskId != null && !a2aTaskId.isBlank()) {
            map.put("a2a_task_id", a2aTaskId);
        }
        map.put("tool_result", toolResult);
        map.put("result_type", resultType);
        map.put("had_placeholder", hadPlaceholder);
        return map;
    }

    @SuppressWarnings("unchecked")
    public static BackgroundDelegationCompletionPayload fromMap(Object raw) {
        if (!(raw instanceof Map<?, ?> rawMap)) {
            throw new IllegalStateException("fromMap() returned no value");
        }
        Map<String, Object> map = new LinkedHashMap<>();
        rawMap.forEach((key, value) -> map.put(String.valueOf(key), value));
        String callId = stringOrNull(map.get("call_id"));
        String toolName = stringOrNull(map.get("tool_name"));
        // stringOrNull 在缺失/空白时已抛异常，这里无需再判空。
        return builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(stringOrNull(map.get("user_query")))
                .hostTaskId(stringOrNull(map.get("host_task_id")))
                .a2aTaskId(stringOrNull(map.get("a2a_task_id")))
                .toolResult(map.get("tool_result"))
                .resultType(stringOrNull(map.get("result_type")))
                .hadPlaceholder(booleanValue(map.get("had_placeholder")))
                .build();
    }

    public static String formatToolContent(BackgroundDelegationCompletionPayload payload) {
        return payload == null ? "" : formatToolResult(payload.getToolResult());
    }

    /**
     * 把工具结果渲染成展示文本。
     *
     * @param toolResult 工具返回值（可能为 null）
     * @return Map 结果优先取 {@code output}，其次取 {@code response}；其余非空值取其字符串形式；null 返回空串
     */
    private static String formatToolResult(Object toolResult) {
        if (toolResult instanceof Map<?, ?> resultMap) {
            Object output = resultMap.get("output");
            if (output == null) {
                output = resultMap.get("response");
            }
            if (output != null && !String.valueOf(output).isBlank()) {
                return String.valueOf(output);
            }
        }
        if (toolResult != null) {
            return String.valueOf(toolResult);
        }
        return "";
    }

    /**
     * Synthetic user turn for Phase 2: embed remote tool output in the query text (InputEvent path).
     */
    public static String buildSyntheticUserQuery(BackgroundDelegationCompletionPayload payload) {
        return formatUserQuery(payload, BackgroundCompletionQueryFormatter.DEFAULT);
    }

    public static String formatUserQuery(
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter formatter) {
        BackgroundCompletionQueryFormatter effective = formatter != null
                ? formatter
                : BackgroundCompletionQueryFormatter.DEFAULT;
        return effective.format(payload);
    }

    public static InputEvent toInputEvent(BackgroundDelegationCompletionPayload payload) {
        return toInputEvent(payload, BackgroundCompletionQueryFormatter.DEFAULT);
    }

    public static InputEvent toInputEvent(
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter formatter) {
        if (payload == null) {
            throw new IllegalArgumentException("payload is required");
        }
        InputEvent event = new InputEvent(List.of(
                new DataFrame.TextDataFrame(formatUserQuery(payload, formatter))));
        event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_BACKGROUND_COMPLETION, true);
        event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_CALL_ID, payload.getCallId());
        if (payload.getHostTaskId() != null && !payload.getHostTaskId().isBlank()) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_HOST_TASK_ID, payload.getHostTaskId());
        }
        if (payload.getA2aTaskId() != null && !payload.getA2aTaskId().isBlank()) {
            event.getMetadata().put(
                    McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID, payload.getA2aTaskId());
        }
        event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_TOOL_NAME, payload.getToolName());
        return event;
    }

    public static boolean isBackgroundCompletionInput(Event event) {
        if (event == null || event.getMetadata() == null) {
            return false;
        }
        return Boolean.TRUE.equals(
                event.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_BACKGROUND_COMPLETION));
    }

    public static boolean isBackgroundCompletionTask(Task task) {
        if (task == null || task.getMetadata() == null) {
            return false;
        }
        return Boolean.TRUE.equals(
                task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_BACKGROUND_COMPLETION));
    }

    public static void copyCompletionMetadata(Event source, Task target) {
        if (source == null || target == null || source.getMetadata() == null) {
            return;
        }
        if (!isBackgroundCompletionInput(source)) {
            return;
        }
        if (target.getMetadata() == null) {
            target.setMetadata(new HashMap<>());
        }
        target.getMetadata().put(
                McpAsyncTaskContracts.METADATA_EVENT_BACKGROUND_COMPLETION, true);
        Object callId = source.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_CALL_ID);
        if (callId != null) {
            target.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_CALL_ID, callId);
        }
        Object hostTaskId = source.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_HOST_TASK_ID);
        if (hostTaskId != null) {
            target.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_HOST_TASK_ID, hostTaskId);
        }
        Object toolName = source.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_TOOL_NAME);
        if (toolName != null) {
            target.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_TOOL_NAME, toolName);
        }
        Object a2aTaskId = source.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (a2aTaskId != null) {
            target.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID, a2aTaskId);
        }
    }

    public static Builder builder() {
        return new Builder();
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        String text = String.valueOf(value);
        if (text.isBlank()) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        return text;
    }

    private static boolean booleanValue(Object value) {
        if (value instanceof Boolean bool) {
            return bool;
        }
        if (value == null) {
            return false;
        }
        return Boolean.parseBoolean(String.valueOf(value));
    }

    public static final class Builder {
        private String callId;
        private String toolName;
        private String userQuery;
        private String hostTaskId;
        private String a2aTaskId;
        private Object toolResult;
        private String resultType;
        private boolean hadPlaceholder;

        public Builder callId(String callId) {
            this.callId = callId;
            return this;
        }

        public Builder toolName(String toolName) {
            this.toolName = toolName;
            return this;
        }

        public Builder userQuery(String userQuery) {
            this.userQuery = userQuery;
            return this;
        }

        public Builder hostTaskId(String hostTaskId) {
            this.hostTaskId = hostTaskId;
            return this;
        }

        public Builder a2aTaskId(String a2aTaskId) {
            this.a2aTaskId = a2aTaskId;
            return this;
        }

        public Builder toolResult(Object toolResult) {
            this.toolResult = toolResult;
            return this;
        }

        public Builder resultType(String resultType) {
            this.resultType = resultType;
            return this;
        }

        public Builder hadPlaceholder(boolean hadPlaceholder) {
            this.hadPlaceholder = hadPlaceholder;
            return this;
        }

        public BackgroundDelegationCompletionPayload build() {
            if (callId == null || callId.isBlank()) {
                throw new IllegalArgumentException("callId is required");
            }
            if (toolName == null || toolName.isBlank()) {
                throw new IllegalArgumentException("toolName is required");
            }
            return new BackgroundDelegationCompletionPayload(this);
        }
    }
}
