/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import java.util.Objects;

/**
 * A toolCall parked after LLM planning and before MCP execution (same callId resume).
 */
public final class GatedToolCall {

    private final String callId;
    private final String toolName;
    private final String argumentsJson;
    private final String hostTaskId;
    /** Human user query at park time (arm prefix already stripped); used on resume UA commit. */
    private final String originalUserQuery;
    private final GatedToolCallStatus status;

    private GatedToolCall(Builder builder) {
        this.callId = builder.callId;
        this.toolName = builder.toolName;
        this.argumentsJson = builder.argumentsJson;
        this.hostTaskId = builder.hostTaskId;
        this.originalUserQuery = builder.originalUserQuery;
        this.status = builder.status != null ? builder.status : GatedToolCallStatus.WAITING;
    }

    public String getCallId() {
        return callId;
    }

    public String getToolName() {
        return toolName;
    }

    public String getArgumentsJson() {
        return argumentsJson;
    }

    public String getHostTaskId() {
        return hostTaskId;
    }

    public String getOriginalUserQuery() {
        return originalUserQuery;
    }

    public GatedToolCallStatus getStatus() {
        return status;
    }

    public boolean isWaiting() {
        return status == GatedToolCallStatus.WAITING;
    }

    public boolean isApproved() {
        return status == GatedToolCallStatus.APPROVED;
    }

    public boolean isBackground() {
        return status == GatedToolCallStatus.BACKGROUND;
    }

    /** Still parked for same-callId resume (WAITING or BACKGROUND). */
    public boolean isResumable() {
        return isWaiting() || isBackground();
    }

    public GatedToolCall withStatus(GatedToolCallStatus next) {
        return builder()
                .callId(callId)
                .toolName(toolName)
                .argumentsJson(argumentsJson)
                .hostTaskId(hostTaskId)
                .originalUserQuery(originalUserQuery)
                .status(next)
                .build();
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {
        private String callId;
        private String toolName;
        private String argumentsJson;
        private String hostTaskId;
        private String originalUserQuery;
        private GatedToolCallStatus status = GatedToolCallStatus.WAITING;

        public Builder callId(String callId) {
            this.callId = callId;
            return this;
        }

        public Builder toolName(String toolName) {
            this.toolName = toolName;
            return this;
        }

        public Builder argumentsJson(String argumentsJson) {
            this.argumentsJson = argumentsJson;
            return this;
        }

        public Builder hostTaskId(String hostTaskId) {
            this.hostTaskId = hostTaskId;
            return this;
        }

        public Builder originalUserQuery(String originalUserQuery) {
            this.originalUserQuery = originalUserQuery;
            return this;
        }

        public Builder status(GatedToolCallStatus status) {
            this.status = status;
            return this;
        }

        public GatedToolCall build() {
            Objects.requireNonNull(callId, "callId");
            if (callId.isBlank()) {
                throw new IllegalArgumentException("callId blank");
            }
            return new GatedToolCall(this);
        }
    }
}
