/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Tracks a remote tool call that has been dispatched but not yet completed.
 * <p>
 * Framework persistence DTO. Application / demo product code should not build this type;
 * unit tests may register rows via {@link InFlightDelegationRegistry} when needed.
 */
public final class InFlightDelegation {

    private final String callId;
    private final String toolName;
    private final String userQuery;
    private final String hostTaskId;
    private final int uaTurnSeq;
    private final boolean placeholderCommitted;
    private final long startedAtMs;

    private InFlightDelegation(Builder builder) {
        this.callId = builder.callId;
        this.toolName = builder.toolName;
        this.userQuery = builder.userQuery;
        this.hostTaskId = builder.hostTaskId;
        this.uaTurnSeq = builder.uaTurnSeq;
        this.placeholderCommitted = builder.placeholderCommitted;
        this.startedAtMs = builder.startedAtMs;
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

    public int getUaTurnSeq() {
        return uaTurnSeq;
    }

    public boolean isPlaceholderCommitted() {
        return placeholderCommitted;
    }

    public long getStartedAtMs() {
        return startedAtMs;
    }

    public InFlightDelegation withPlaceholderCommitted(boolean committed) {
        return builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(userQuery)
                .hostTaskId(hostTaskId)
                .uaTurnSeq(uaTurnSeq)
                .placeholderCommitted(committed)
                .startedAtMs(startedAtMs)
                .build();
    }

    public Map<String, Object> toMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("call_id", callId);
        map.put("tool_name", toolName);
        map.put("user_query", userQuery);
        map.put("host_task_id", hostTaskId);
        map.put("ua_turn_seq", uaTurnSeq);
        map.put("placeholder_committed", placeholderCommitted);
        map.put("started_at_ms", startedAtMs);
        return map;
    }

    @SuppressWarnings("unchecked")
    public static InFlightDelegation fromMap(Object raw) {
        if (!(raw instanceof Map<?, ?> rawMap)) {
            return null;
        }
        Map<String, Object> map = new LinkedHashMap<>();
        rawMap.forEach((key, value) -> map.put(String.valueOf(key), value));
        String callId = stringOrNull(map.get("call_id"));
        String toolName = stringOrNull(map.get("tool_name"));
        if (callId == null || toolName == null) {
            return null;
        }
        return builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(stringOrNull(map.get("user_query")))
                .hostTaskId(stringOrNull(map.get("host_task_id")))
                .uaTurnSeq(intValue(map.get("ua_turn_seq"), -1))
                .placeholderCommitted(booleanValue(map.get("placeholder_committed")))
                .startedAtMs(longValue(map.get("started_at_ms"), 0L))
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

    private static int intValue(Object value, int defaultValue) {
        if (value instanceof Number number) {
            return number.intValue();
        }
        if (value == null) {
            return defaultValue;
        }
        try {
            return Integer.parseInt(String.valueOf(value));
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
        private String callId;
        private String toolName;
        private String userQuery;
        private String hostTaskId;
        private int uaTurnSeq = -1;
        private boolean placeholderCommitted;
        private long startedAtMs = System.currentTimeMillis();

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

        public Builder uaTurnSeq(int uaTurnSeq) {
            this.uaTurnSeq = uaTurnSeq;
            return this;
        }

        public Builder placeholderCommitted(boolean placeholderCommitted) {
            this.placeholderCommitted = placeholderCommitted;
            return this;
        }

        public Builder startedAtMs(long startedAtMs) {
            this.startedAtMs = startedAtMs;
            return this;
        }

        public InFlightDelegation build() {
            if (callId == null || callId.isBlank()) {
                throw new IllegalArgumentException("callId is required");
            }
            if (toolName == null || toolName.isBlank()) {
                throw new IllegalArgumentException("toolName is required");
            }
            return new InFlightDelegation(this);
        }
    }
}
