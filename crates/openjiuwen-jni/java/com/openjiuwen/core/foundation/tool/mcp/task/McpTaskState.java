/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

import java.util.Map;

/**
 * Snapshot of an MCP task returned by {@code tasks/get} or task creation.
 * <p>
 * Field names follow the MCP Tasks extension specification
 * ({@code io.modelcontextprotocol/tasks}); legacy server payloads without the
 * {@code Ms} suffix are also supported.
 */
public record McpTaskState(
        String taskId,
        McpTaskStatus status,
        String statusMessage,
        long pollIntervalMs,
        Long ttlMs,
        Map<String, Object> inputRequests,
        Object finalResult,
        Boolean pendingUserChoice) {

    /** Compact constructor for callers that omit {@code pendingUserChoice}. */
    public McpTaskState(
            String taskId,
            McpTaskStatus status,
            String statusMessage,
            long pollIntervalMs,
            Long ttlMs,
            Map<String, Object> inputRequests,
            Object finalResult) {
        this(taskId, status, statusMessage, pollIntervalMs, ttlMs, inputRequests, finalResult, null);
    }

    /** Default poll interval when the server omits or provides an invalid value. */
    static final long DEFAULT_POLL_INTERVAL_MS = 1_000L;

    public McpTaskState {
        if (taskId == null || taskId.isBlank()) {
            throw new IllegalArgumentException("taskId is required");
        }
        if (status == null) {
            throw new IllegalArgumentException("status is required");
        }
        if (pollIntervalMs <= 0) {
            pollIntervalMs = DEFAULT_POLL_INTERVAL_MS;
        }
        if (inputRequests == null) {
            inputRequests = Map.of();
        }
    }
}
