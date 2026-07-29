/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.progress;

import java.util.concurrent.ConcurrentHashMap;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;

/**
 * Captures MCP async task progress payloads on the DA delegate session, keyed by
 * {@code mcp_task_id}, for progress rails ({@code StopOnMcpTaskProgressRail},
 * {@code McpTaskProgressNotifyRail}). Prefer task-bound payload from routing metadata;
 * this holder is a publish-time side cache for parallel progress rounds.
 */
public final class McpAsyncTaskProgressHolder {

    private static final ConcurrentHashMap<String, McpAsyncTaskProgressPayload> BY_MCP_TASK_ID =
            new ConcurrentHashMap<>();

    private McpAsyncTaskProgressHolder() {
    }

    public static void capture(McpAsyncTaskProgressPayload payload) {
        if (payload == null) {
            return;
        }
        String mcpTaskId = payload.getMcpTaskId();
        if (mcpTaskId == null || mcpTaskId.isBlank()) {
            return;
        }
        BY_MCP_TASK_ID.put(mcpTaskId, payload);
    }

    public static McpAsyncTaskProgressPayload peek(String mcpTaskId) {
        if (mcpTaskId == null || mcpTaskId.isBlank()) {
            return null;
        }
        return BY_MCP_TASK_ID.get(mcpTaskId);
    }

    public static McpAsyncTaskProgressPayload poll(String mcpTaskId) {
        if (mcpTaskId == null || mcpTaskId.isBlank()) {
            return null;
        }
        return BY_MCP_TASK_ID.remove(mcpTaskId);
    }

    public static void clear(String mcpTaskId) {
        if (mcpTaskId != null && !mcpTaskId.isBlank()) {
            BY_MCP_TASK_ID.remove(mcpTaskId);
        }
    }
}
