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
 * Payload for ui-agent async MCP progress delivered to SA via A2A long-hang or synthetic
 * {@link com.openjiuwen.core.controller.schema.InputEvent} rounds.
 */
public final class RemoteDelegationProgressPayload {

    public static final String STAGE_WORKING = "working";
    public static final String STAGE_INPUT_REQUIRED = "input_required";
    public static final String STAGE_COMPLETED = "completed";
    public static final String STAGE_CANCELLED = "cancelled";
    public static final String STAGE_FAILED = "failed";

    public static final String SYNTHETIC_USER_QUERY_PREFIX = "远程委派进度通知：";

    private final String saSessionId;
    private final String stage;
    private final String message;
    private final String toolName;
    private final String mcpTaskId;
    private final String correlationId;
    private final String a2aTaskId;
    private final String callId;

    private RemoteDelegationProgressPayload(Builder builder) {
        this.saSessionId = builder.saSessionId;
        this.stage = builder.stage;
        this.message = builder.message;
        this.toolName = builder.toolName;
        this.mcpTaskId = builder.mcpTaskId;
        this.correlationId = builder.correlationId;
        this.a2aTaskId = builder.a2aTaskId;
        this.callId = builder.callId;
    }

    public String getSaSessionId() {
        return saSessionId;
    }

    public String getStage() {
        return stage;
    }

    public String getMessage() {
        return message;
    }

    public String getToolName() {
        return toolName;
    }

    public String getMcpTaskId() {
        return mcpTaskId;
    }

    public String getCorrelationId() {
        return correlationId;
    }

    public String getA2aTaskId() {
        return a2aTaskId;
    }

    public String getCallId() {
        return callId;
    }

    public boolean isInputRequired() {
        return STAGE_INPUT_REQUIRED.equalsIgnoreCase(stage);
    }

    public boolean isTerminal() {
        return STAGE_COMPLETED.equalsIgnoreCase(stage)
                || STAGE_CANCELLED.equalsIgnoreCase(stage)
                || STAGE_FAILED.equalsIgnoreCase(stage);
    }

    /** MCP Tasks long-hang progress carries a task id; routing uses this, not remote agent name. */
    public boolean isMcpTaskProgress() {
        return mcpTaskId != null && !mcpTaskId.isBlank();
    }

    public Map<String, Object> toProgressMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("sa_session_id", saSessionId);
        map.put("stage", stage);
        map.put("message", message != null ? message : "");
        if (toolName != null) {
            map.put("source_agent", toolName);
        }
        if (mcpTaskId != null) {
            map.put("mcp_task_id", mcpTaskId);
        }
        if (correlationId != null) {
            map.put("correlation_id", correlationId);
        }
        if (a2aTaskId != null) {
            map.put("a2a_task_id", a2aTaskId);
        }
        if (callId != null) {
            map.put("call_id", callId);
        }
        return map;
    }

    public static RemoteDelegationProgressPayload fromProgressMap(Map<String, Object> raw) {
        if (raw == null || raw.isEmpty()) {
            throw new IllegalStateException("fromProgressMap() returned no value");
        }
        String sessionId = stringOrNull(raw.get("sa_session_id"));
        String stage = stringOrNull(raw.get("stage"));
        if (sessionId == null || stage == null) {
            throw new IllegalStateException("fromProgressMap() returned no value");
        }
        String message = stringOrNull(raw.get("message"));
        return builder()
                .saSessionId(sessionId)
                .stage(stage)
                .message(message != null ? message : "")
                .toolName(stringOrNull(raw.get("source_agent")))
                .mcpTaskId(stringOrNull(raw.get("mcp_task_id")))
                .correlationId(stringOrNull(raw.get("correlation_id")))
                .a2aTaskId(stringOrNull(raw.get("a2a_task_id")))
                .callId(stringOrNull(raw.get("call_id")))
                .build();
    }

    public static boolean isRemoteDelegationProgressQuery(String query) {
        return query != null && query.startsWith(SYNTHETIC_USER_QUERY_PREFIX);
    }

    public static String buildSyntheticUserQuery(RemoteDelegationProgressPayload payload) {
        if (payload == null) {
            return "";
        }
        String agent = payload.getToolName() != null ? payload.getToolName() : "remote-agent";
        String body = payload.getMessage() != null && !payload.getMessage().isBlank()
                ? payload.getMessage().trim()
                : "（无正文）";
        return "远程委派进度通知：" + agent + "，stage=" + payload.getStage()
                + "，mcp_task_id=" + (payload.getMcpTaskId() != null ? payload.getMcpTaskId() : "?")
                + "。\n通知正文：\n" + body;
    }

    public static InputEvent toInputEvent(RemoteDelegationProgressPayload payload) {
        if (payload == null) {
            throw new IllegalArgumentException("payload is required");
        }
        InputEvent event = new InputEvent(List.of(new DataFrame.TextDataFrame(buildSyntheticUserQuery(payload))));
        event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PROGRESS, true);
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
        if (payload.getCallId() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_CALL_ID, payload.getCallId());
        }
        if (payload.getA2aTaskId() != null) {
            event.getMetadata().put(McpAsyncTaskContracts.METADATA_EVENT_A2A_TASK_ID, payload.getA2aTaskId());
        }
        event.getMetadata().put(
                McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD,
                new LinkedHashMap<>(payload.toProgressMap()));
        return event;
    }

    public static boolean isRemoteDelegationProgressInput(Event event) {
        if (event == null || event.getMetadata() == null) {
            return false;
        }
        return Boolean.TRUE.equals(
                event.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PROGRESS));
    }

    public static boolean isRemoteDelegationProgressTask(Task task) {
        if (task == null || task.getMetadata() == null) {
            return false;
        }
        return Boolean.TRUE.equals(
                task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PROGRESS));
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
    public static RemoteDelegationProgressPayload readProgressPayload(Task task) {
        if (task == null || task.getMetadata() == null) {
            throw new IllegalStateException("readProgressPayload() returned no value");
        }
        Object raw = task.getMetadata().get(McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD);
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
        if (!isRemoteDelegationProgressInput(source)) {
            return;
        }
        if (target.getMetadata() == null) {
            target.setMetadata(new HashMap<>());
        }
        target.getMetadata().put(
                McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PROGRESS, true);
        for (String key : List.of(
                McpAsyncTaskContracts.METADATA_EVENT_PROGRESS_STAGE,
                McpAsyncTaskContracts.METADATA_EVENT_MCP_TASK_ID,
                McpAsyncTaskContracts.METADATA_EVENT_CORRELATION_ID,
                McpAsyncTaskContracts.METADATA_EVENT_TOOL_NAME,
                McpAsyncTaskContracts.METADATA_EVENT_CALL_ID,
                McpAsyncTaskContracts.METADATA_EVENT_A2A_TASK_ID,
                McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD)) {
            Object value = source.getMetadata().get(key);
            if (value != null) {
                if (McpAsyncTaskContracts.METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD.equals(key)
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

    public static final class Builder {
        private String saSessionId;
        private String stage;
        private String message;
        private String toolName;
        private String mcpTaskId;
        private String correlationId;
        private String a2aTaskId;
        private String callId;

        public Builder saSessionId(String saSessionId) {
            this.saSessionId = saSessionId;
            return this;
        }

        public Builder stage(String stage) {
            this.stage = stage;
            return this;
        }

        public Builder message(String message) {
            this.message = message;
            return this;
        }

        public Builder toolName(String toolName) {
            this.toolName = toolName;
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

        public Builder a2aTaskId(String a2aTaskId) {
            this.a2aTaskId = a2aTaskId;
            return this;
        }

        public Builder callId(String callId) {
            this.callId = callId;
            return this;
        }

        public RemoteDelegationProgressPayload build() {
            if (saSessionId == null || saSessionId.isBlank()) {
                throw new IllegalArgumentException("saSessionId is required");
            }
            if (stage == null || stage.isBlank()) {
                throw new IllegalArgumentException("stage is required");
            }
            return new RemoteDelegationProgressPayload(this);
        }
    }
}
