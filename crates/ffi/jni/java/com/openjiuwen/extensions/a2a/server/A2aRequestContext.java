/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Per-request context for A2A server execution.
 * <p>
 * Mirrors AgentScope's {@code AgentRequestOptions}.
 */
public final class A2aRequestContext {

    private final String taskId;
    private final String sessionId;
    private final String userId;
    private final Map<String, Object> metadata;

    private A2aRequestContext(Builder builder) {
        this.taskId = builder.taskId;
        this.sessionId = builder.sessionId;
        this.userId = builder.userId;
        this.metadata = builder.metadata == null
                ? Map.of()
                : Collections.unmodifiableMap(new LinkedHashMap<>(builder.metadata));
    }

    public String getTaskId() {
        return taskId;
    }

    public String getSessionId() {
        return sessionId;
    }

    public String getUserId() {
        return userId;
    }

    public Map<String, Object> getMetadata() {
        return metadata;
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {
        private String taskId;
        private String sessionId;
        private String userId;
        private Map<String, Object> metadata;

        public Builder taskId(String taskId) {
            this.taskId = taskId;
            return this;
        }

        public Builder sessionId(String sessionId) {
            this.sessionId = sessionId;
            return this;
        }

        public Builder userId(String userId) {
            this.userId = userId;
            return this;
        }

        public Builder metadata(Map<String, Object> metadata) {
            this.metadata = metadata;
            return this;
        }

        public A2aRequestContext build() {
            return new A2aRequestContext(this);
        }
    }
}
