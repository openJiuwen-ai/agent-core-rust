/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Payload for delegated MCP async task progress delivered to the domain agent (DA)
 * delegate session before A2A handoff settles to SA.
 */
public final class McpAsyncTaskProgressPayload {

    public static final String SYNTHETIC_USER_QUERY_PREFIX = "MCP 异步任务进度通知：";

    private final String stage;
    private final String message;
    private final String mcpTaskId;
    private final String correlationId;
    private final String saSessionId;
    private final String toolName;
    private final String a2aTaskId;
    private final String sourceAgent;
    private final Map<String, Object> requestedSchema;
    private final Boolean pendingUserChoice;

    private McpAsyncTaskProgressPayload(Builder builder) {
        this.stage = builder.stage;
        this.message = builder.message;
        this.mcpTaskId = builder.mcpTaskId;
        this.correlationId = builder.correlationId;
        this.saSessionId = builder.saSessionId;
        this.toolName = builder.toolName;
        this.a2aTaskId = builder.a2aTaskId;
        this.sourceAgent = builder.sourceAgent;
        this.requestedSchema = builder.requestedSchema;
        this.pendingUserChoice = builder.pendingUserChoice;
    }

    public String getStage() {
        return stage;
    }

    public String getMessage() {
        return message;
    }

    public String getMcpTaskId() {
        return mcpTaskId;
    }

    public String getCorrelationId() {
        return correlationId;
    }

    public String getSaSessionId() {
        return saSessionId;
    }

    public String getToolName() {
        return toolName;
    }

    public String getA2aTaskId() {
        return a2aTaskId;
    }

    public String getSourceAgent() {
        return sourceAgent;
    }

    public Map<String, Object> getRequestedSchema() {
        return requestedSchema;
    }

    public Boolean getPendingUserChoice() {
        return pendingUserChoice;
    }

    public boolean isPendingUserChoice() {
        return Boolean.TRUE.equals(pendingUserChoice);
    }

    public boolean isInputRequired() {
        return RemoteDelegationProgressPayload.STAGE_INPUT_REQUIRED.equalsIgnoreCase(stage);
    }

    public boolean isTerminal() {
        return RemoteDelegationProgressPayload.STAGE_COMPLETED.equalsIgnoreCase(stage)
                || RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(stage)
                || RemoteDelegationProgressPayload.STAGE_FAILED.equalsIgnoreCase(stage);
    }

    public Map<String, Object> toNotifyMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("stage", stage);
        map.put("message", message != null ? message : "");
        if (saSessionId != null) {
            map.put("sessionId", saSessionId);
            map.put("sa_session_id", saSessionId);
        } else {
            map.put("sessionId", "");
            map.put("sa_session_id", "");
        }
        if (mcpTaskId != null) {
            map.put("mcp_task_id", mcpTaskId);
        }
        if (correlationId != null) {
            map.put("correlation_id", correlationId);
        }
        if (toolName != null) {
            map.put("tool_name", toolName);
        }
        if (sourceAgent != null) {
            map.put("source_agent", sourceAgent);
        }
        if (a2aTaskId != null) {
            map.put("a2a_task_id", a2aTaskId);
        }
        if (requestedSchema != null && !requestedSchema.isEmpty()) {
            map.put("requestedSchema", requestedSchema);
        }
        if (pendingUserChoice != null) {
            map.put("pending_user_choice", pendingUserChoice);
        }
        return map;
    }

    @SuppressWarnings("unchecked")
    public static McpAsyncTaskProgressPayload fromProgressMap(Map<String, Object> raw) {
        if (raw == null || raw.isEmpty()) {
            throw new IllegalStateException("fromProgressMap() returned no value");
        }
        String stage = stringOrNull(raw.get("stage"));
        if (stage == null) {
            throw new IllegalStateException("fromProgressMap() returned no value");
        }
        Map<String, Object> requestedSchema;
        Object schemaRaw = raw.get("requestedSchema");
        if (schemaRaw instanceof Map<?, ?> schemaMap) {
            requestedSchema = new LinkedHashMap<>();
            schemaMap.forEach((key, value) -> requestedSchema.put(String.valueOf(key), value));
        } else {
            requestedSchema = null;
        }
        return builder()
                .stage(stage)
                .message(stringOrNull(raw.get("message")))
                .mcpTaskId(stringOrNull(raw.get("mcp_task_id")))
                .correlationId(stringOrNull(raw.get("correlation_id")))
                .saSessionId(stringOrNull(raw.get("sessionId")) != null
                        ? stringOrNull(raw.get("sessionId"))
                        : stringOrNull(raw.get("sa_session_id")))
                .toolName(stringOrNull(raw.get("tool_name")))
                .a2aTaskId(stringOrNull(raw.get("a2a_task_id")))
                .sourceAgent(stringOrNull(raw.get("source_agent")))
                .requestedSchema(requestedSchema)
                .pendingUserChoice(booleanOrNull(raw.get("pending_user_choice")))
                .build();
    }

    public static boolean isMcpAsyncTaskProgressQuery(String query) {
        return query != null && query.startsWith(SYNTHETIC_USER_QUERY_PREFIX);
    }

    public static String buildSyntheticUserQuery(McpAsyncTaskProgressPayload payload) {
        if (payload == null) {
            return "";
        }
        String body = payload.getMessage() != null && !payload.getMessage().isBlank()
                ? payload.getMessage().trim()
                : "（无正文）";
        return SYNTHETIC_USER_QUERY_PREFIX + "stage=" + payload.getStage()
                + "，mcp_task_id=" + (payload.getMcpTaskId() != null ? payload.getMcpTaskId() : "?")
                + "。\n通知正文：\n" + body;
    }

    public static InputEvent toInputEvent(McpAsyncTaskProgressPayload payload) {
        if (payload == null) {
            throw new IllegalArgumentException("payload is required");
        }
        InputEvent event = new InputEvent(List.of(new DataFrame.TextDataFrame(buildSyntheticUserQuery(payload))));
        event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS, true);
        event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_PROGRESS_STAGE, payload.getStage());
        if (payload.getMcpTaskId() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_MCP_TASK_ID, payload.getMcpTaskId());
        }
        if (payload.getCorrelationId() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_CORRELATION_ID, payload.getCorrelationId());
        }
        if (payload.getToolName() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_TOOL_NAME, payload.getToolName());
        }
        if (payload.getA2aTaskId() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_A2A_TASK_ID, payload.getA2aTaskId());
        }
        if (payload.getSaSessionId() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_SA_SESSION_ID, payload.getSaSessionId());
        }
        event.getMetadata().put(
                McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD,
                new LinkedHashMap<>(payload.toNotifyMap()));
        return event;
    }

    public static boolean isMcpAsyncTaskProgressInput(Event event) {
        if (event == null || event.getMetadata() == null) {
            return false;
        }
        return Boolean.TRUE.equals(
                event.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS));
    }

    public static boolean isMcpAsyncTaskProgressTask(Task task) {
        if (task == null || task.getMetadata() == null) {
            return false;
        }
        return Boolean.TRUE.equals(
                task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS));
    }

    public static String readProgressStage(Task task) {
        if (task == null || task.getMetadata() == null) {
            return "";
        }
        Object stage = task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_PROGRESS_STAGE);
        return stage != null ? String.valueOf(stage) : "";
    }

    public static String readMcpTaskId(Task task) {
        if (task == null || task.getMetadata() == null) {
            throw new IllegalStateException("readMcpTaskId() returned no value");
        }
        Object mcpTaskId = task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_MCP_TASK_ID);
        if (!(mcpTaskId != null)) {
            throw new IllegalStateException("readMcpTaskId() returned no value");
        }
        return String.valueOf(mcpTaskId);
    }

    @SuppressWarnings("unchecked")
    public static McpAsyncTaskProgressPayload readProgressPayload(Task task) {
        if (task == null || task.getMetadata() == null) {
            throw new IllegalStateException("readProgressPayload() returned no value");
        }
        Object raw = task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD);
        if (!(raw instanceof Map<?, ?> map) || map.isEmpty()) {
            throw new IllegalStateException("readProgressPayload() returned no value");
        }
        Map<String, Object> progressMap = new LinkedHashMap<>();
        map.forEach((key, value) -> progressMap.put(String.valueOf(key), value));
        return fromProgressMap(progressMap);
    }

    public static void copyProgressMetadata(Event source, Task target) {
        if (source == null || target == null || source.getMetadata() == null) {
            return;
        }
        if (!isMcpAsyncTaskProgressInput(source)) {
            return;
        }
        if (target.getMetadata() == null) {
            target.setMetadata(new HashMap<>());
        }
        target.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS, true);
        for (String key : List.of(
                McpAsyncTaskContracts.METADATA_EVENT_PROGRESS_STAGE,
                McpAsyncTaskContracts.METADATA_EVENT_MCP_TASK_ID,
                McpAsyncTaskContracts.METADATA_EVENT_CORRELATION_ID,
                McpAsyncTaskContracts.METADATA_EVENT_TOOL_NAME,
                McpAsyncTaskContracts.METADATA_EVENT_A2A_TASK_ID,
                McpAsyncTaskContracts.METADATA_EVENT_SA_SESSION_ID,
                McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD)) {
            Object value = source.getMetadata().get(key);
            if (value != null) {
                if (McpAsyncTaskContracts.METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD.equals(key)
                        && value instanceof Map<?, ?> map) {
                    Map<String, Object> copy = new LinkedHashMap<>();
                    map.forEach((entryKey, entryValue) -> copy.put(String.valueOf(entryKey), entryValue));
                    target.getMetadata().put(key, copy);
                } else {
                    target.getMetadata().put(key, value);
                }
            }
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

    private static Boolean booleanOrNull(Object value) {
        if (value == null) {
            throw new IllegalStateException("booleanOrNull() returned no value");
        }
        if (value instanceof Boolean bool) {
            return bool;
        }
        return Boolean.parseBoolean(String.valueOf(value));
    }

    public static final class Builder {
        private String stage;
        private String message;
        private String mcpTaskId;
        private String correlationId;
        private String saSessionId;
        private String toolName;
        private String a2aTaskId;
        private String sourceAgent;
        private Map<String, Object> requestedSchema;
        private Boolean pendingUserChoice;

        public Builder stage(String stage) {
            this.stage = stage;
            return this;
        }

        public Builder message(String message) {
            this.message = message;
            return this;
        }

        public Builder mcpTaskId(String mcpTaskId) {
            this.mcpTaskId = mcpTaskId;
            return this;
        }

        public Builder correlationId(String correlationId) {
            this.correlationId = correlationId;
            return this;
        }

        public Builder saSessionId(String saSessionId) {
            this.saSessionId = saSessionId;
            return this;
        }

        public Builder toolName(String toolName) {
            this.toolName = toolName;
            return this;
        }

        public Builder a2aTaskId(String a2aTaskId) {
            this.a2aTaskId = a2aTaskId;
            return this;
        }

        public Builder sourceAgent(String sourceAgent) {
            this.sourceAgent = sourceAgent;
            return this;
        }

        public Builder requestedSchema(Map<String, Object> requestedSchema) {
            this.requestedSchema = requestedSchema;
            return this;
        }

        public Builder pendingUserChoice(Boolean pendingUserChoice) {
            this.pendingUserChoice = pendingUserChoice;
            return this;
        }

        public McpAsyncTaskProgressPayload build() {
            if (stage == null || stage.isBlank()) {
                throw new IllegalArgumentException("stage is required");
            }
            return new McpAsyncTaskProgressPayload(this);
        }
    }
}
