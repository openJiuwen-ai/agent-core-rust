/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Correlates a ui-agent async MCP task with the originating SA delegation context.
 */
public final class AsyncDelegationBridge {

    private final String saSessionId;
    private final String delegateSessionId;
    private final String remoteAgentId;
    private final String a2aTaskId;
    private final String mcpTaskId;
    private final String delegateCallId;

    private AsyncDelegationBridge(Builder builder) {
        this.saSessionId = builder.saSessionId;
        this.delegateSessionId = builder.delegateSessionId;
        this.remoteAgentId = builder.remoteAgentId;
        this.a2aTaskId = builder.a2aTaskId;
        this.mcpTaskId = builder.mcpTaskId;
        this.delegateCallId = builder.delegateCallId;
    }

    public String getSaSessionId() {
        return saSessionId;
    }

    public String getDelegateSessionId() {
        return delegateSessionId;
    }

    public String getRemoteAgentId() {
        return remoteAgentId;
    }

    public String getA2aTaskId() {
        return a2aTaskId;
    }

    public String getMcpTaskId() {
        return mcpTaskId;
    }

    public String getDelegateCallId() {
        return delegateCallId;
    }

    public boolean isDelegated() {
        return saSessionId != null && !saSessionId.isBlank()
                && delegateSessionId != null && !delegateSessionId.isBlank();
    }

    public Map<String, Object> toMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("sa_session_id", saSessionId);
        map.put("delegate_session_id", delegateSessionId);
        map.put("remote_agent_id", remoteAgentId);
        map.put("a2a_task_id", a2aTaskId);
        map.put("mcp_task_id", mcpTaskId);
        map.put("delegate_call_id", delegateCallId);
        return map;
    }

    public static String resolveSaSessionId(String delegateSessionId) {
        if (delegateSessionId == null || delegateSessionId.isBlank()) {
            return null;
        }
        String infix = PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX;
        int index = delegateSessionId.indexOf(infix);
        if (index <= 0) {
            return null;
        }
        return delegateSessionId.substring(0, index);
    }

    public static String resolveRemoteAgentId(String delegateSessionId) {
        if (delegateSessionId == null || delegateSessionId.isBlank()) {
            return null;
        }
        String infix = PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX;
        int index = delegateSessionId.indexOf(infix);
        if (index < 0 || index + infix.length() >= delegateSessionId.length()) {
            return null;
        }
        return delegateSessionId.substring(index + infix.length());
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {
        private String saSessionId;
        private String delegateSessionId;
        private String remoteAgentId;
        private String a2aTaskId;
        private String mcpTaskId;
        private String delegateCallId;

        public Builder saSessionId(String saSessionId) {
            this.saSessionId = saSessionId;
            return this;
        }

        public Builder delegateSessionId(String delegateSessionId) {
            this.delegateSessionId = delegateSessionId;
            return this;
        }

        public Builder remoteAgentId(String remoteAgentId) {
            this.remoteAgentId = remoteAgentId;
            return this;
        }

        public Builder a2aTaskId(String a2aTaskId) {
            this.a2aTaskId = a2aTaskId;
            return this;
        }

        public Builder mcpTaskId(String mcpTaskId) {
            this.mcpTaskId = mcpTaskId;
            return this;
        }

        public Builder delegateCallId(String delegateCallId) {
            this.delegateCallId = delegateCallId;
            return this;
        }

        public AsyncDelegationBridge build() {
            return new AsyncDelegationBridge(this);
        }
    }
}
