/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.duplexagent.async.runner.McpAsyncTaskContext;

/**
 * Layer B lifecycle operations for async MCP tasks.
 */
public final class McpAsyncTaskOperations {

    private McpAsyncTaskOperations() {
    }

    /**
     * Cancels a live async MCP task by its server task id.
     *
     * @return {@code true} when a live context was found and cancelled
     */
    public static boolean cancelTask(String mcpTaskId) {
        return McpAsyncTaskContext.cancelByTaskId(mcpTaskId);
    }

    /**
     * Refreshes the delegation A2A task id on a live async MCP runner context.
     */
    public static void refreshDelegationA2aTaskId(String mcpTaskId, String a2aTaskId) {
        McpAsyncTaskContext liveContext = McpAsyncTaskContext.findLiveContext(mcpTaskId);
        if (liveContext != null) {
            liveContext.refreshDelegationA2aTaskId(a2aTaskId);
        }
    }
}
