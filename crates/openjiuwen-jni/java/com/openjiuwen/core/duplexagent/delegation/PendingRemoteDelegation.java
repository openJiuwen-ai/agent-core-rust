/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import java.util.LinkedHashMap;
import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;

/**
 * Tracks a remote agent A2A task suspended in {@code input-required} state.
 * <p>
 * Framework persistence DTO. Application / demo code should use
 * {@link com.openjiuwen.core.duplexagent.schema.PendingRemoteView} via
 * {@link com.openjiuwen.core.duplexagent.DuplexDelegationSession}.
 */
public final class PendingRemoteDelegation {

    private final String remoteAgentId;
    private final String a2aTaskId;
    private final String childConversationId;
    private final String pendingPrompt;
    private final String remoteBaseUrl;
    private final String mcpTaskId;
    private final boolean asyncMcpInFlight;
    private final long createdAtMs;

    private PendingRemoteDelegation(Builder builder) {
        this.remoteAgentId = builder.remoteAgentId;
        this.a2aTaskId = builder.a2aTaskId;
        this.childConversationId = builder.childConversationId;
        this.pendingPrompt = builder.pendingPrompt;
        this.remoteBaseUrl = builder.remoteBaseUrl;
        this.mcpTaskId = builder.mcpTaskId;
        this.asyncMcpInFlight = builder.asyncMcpInFlight;
        this.createdAtMs = builder.createdAtMs;
    }

    public String getRemoteAgentId() {
        return remoteAgentId;
    }

    public String getA2aTaskId() {
        return a2aTaskId;
    }

    public String getChildConversationId() {
        return childConversationId;
    }

    public String getPendingPrompt() {
        return pendingPrompt;
    }

    public long getCreatedAtMs() {
        return createdAtMs;
    }

    public String getRemoteBaseUrl() {
        return remoteBaseUrl;
    }

    public String getMcpTaskId() {
        return mcpTaskId;
    }

    public boolean isAsyncMcpInFlight() {
        return asyncMcpInFlight;
    }

    /** Stable child conversation id for a host session + remote agent. */
    public static String buildChildConversationId(String parentSessionId, String agentId) {
        if (parentSessionId == null || parentSessionId.isBlank()) {
            return agentId;
        }
        if (agentId == null || agentId.isBlank()) {
            return parentSessionId;
        }
        return parentSessionId + PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX + agentId;
    }

    public Map<String, Object> toMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("remote_agent_id", remoteAgentId);
        map.put("a2a_task_id", a2aTaskId);
        map.put("child_conversation_id", childConversationId);
        map.put("pending_prompt", pendingPrompt);
        map.put(PendingRemoteDelegationKeys.REMOTE_BASE_URL, remoteBaseUrl);
        map.put("mcp_task_id", mcpTaskId);
        map.put("async_mcp_in_flight", asyncMcpInFlight);
        map.put("created_at_ms", createdAtMs);
        return map;
    }

    @SuppressWarnings("unchecked")
    public static PendingRemoteDelegation fromMap(Object raw) {
        if (!(raw instanceof Map<?, ?> rawMap)) {
            return null;
        }
        Map<String, Object> map = new LinkedHashMap<>();
        rawMap.forEach((key, value) -> map.put(String.valueOf(key), value));
        String remoteAgentId = stringOrNull(map.get("remote_agent_id"));
        if (remoteAgentId == null) {
            return null;
        }
        return builder()
                .remoteAgentId(remoteAgentId)
                .a2aTaskId(stringOrNull(map.get("a2a_task_id")))
                .childConversationId(stringOrNull(map.get("child_conversation_id")))
                .pendingPrompt(stringOrNull(map.get("pending_prompt")))
                .remoteBaseUrl(stringOrNull(map.get(PendingRemoteDelegationKeys.REMOTE_BASE_URL)))
                .mcpTaskId(stringOrNull(map.get("mcp_task_id")))
                .asyncMcpInFlight(booleanValue(map.get("async_mcp_in_flight")))
                .createdAtMs(longValue(map.get("created_at_ms"), 0L))
                .build();
    }

    public static Builder builder() {
        return new Builder();
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value);
        return text.isBlank() ? null : text;
    }

    private static long longValue(Object value, long defaultValue) {
        if (value instanceof Number number) {
            return number.longValue();
        }
        if (value == null) {
            return defaultValue;
        }
        try {
            return Long.parseLong(String.valueOf(value));
        } catch (NumberFormatException ignored) {
            return defaultValue;
        }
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
        private String remoteAgentId;
        private String a2aTaskId;
        private String childConversationId;
        private String pendingPrompt;
        private String remoteBaseUrl;
        private String mcpTaskId;
        private boolean asyncMcpInFlight;
        private long createdAtMs = System.currentTimeMillis();

        public Builder remoteAgentId(String remoteAgentId) {
            this.remoteAgentId = remoteAgentId;
            return this;
        }

        public Builder a2aTaskId(String a2aTaskId) {
            this.a2aTaskId = a2aTaskId;
            return this;
        }

        public Builder childConversationId(String childConversationId) {
            this.childConversationId = childConversationId;
            return this;
        }

        public Builder pendingPrompt(String pendingPrompt) {
            this.pendingPrompt = pendingPrompt;
            return this;
        }

        public Builder remoteBaseUrl(String remoteBaseUrl) {
            this.remoteBaseUrl = remoteBaseUrl;
            return this;
        }

        public Builder mcpTaskId(String mcpTaskId) {
            this.mcpTaskId = mcpTaskId;
            return this;
        }

        public Builder asyncMcpInFlight(boolean asyncMcpInFlight) {
            this.asyncMcpInFlight = asyncMcpInFlight;
            return this;
        }

        public Builder createdAtMs(long createdAtMs) {
            this.createdAtMs = createdAtMs;
            return this;
        }

        public PendingRemoteDelegation build() {
            if (remoteAgentId == null || remoteAgentId.isBlank()) {
                throw new IllegalArgumentException("remoteAgentId is required");
            }
            return new PendingRemoteDelegation(this);
        }
    }
}
