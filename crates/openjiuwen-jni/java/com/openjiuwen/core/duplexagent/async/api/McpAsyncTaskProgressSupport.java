/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.duplexagent.async.progress.McpAsyncTaskProgressDeliveryLatch;
import com.openjiuwen.core.duplexagent.async.progress.McpAsyncTaskProgressHolder;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

/**
 * Layer B helpers for resolving and settling MCP async task progress payloads.
 */
public final class McpAsyncTaskProgressSupport {

    private McpAsyncTaskProgressSupport() {
    }

    /**
     * Resolves the progress payload for a background completion round.
     * Prefers the task-bound payload on {@link ReactLoop}; falls back to the holder cache.
     */
    public static McpAsyncTaskProgressPayload resolveProgressPayload(String mcpTaskId) {
        McpAsyncTaskProgressPayload payload = ReactLoop.getMcpAsyncTaskProgressPayload();
        if (payload == null && mcpTaskId != null) {
            payload = McpAsyncTaskProgressHolder.poll(mcpTaskId);
        }
        if (payload == null && mcpTaskId != null) {
            payload = McpAsyncTaskProgressHolder.peek(mcpTaskId);
        }
        return payload;
    }

    /**
     * Cleans up holder state and releases delivery latches after A2A settle.
     */
    public static void afterProgressSettled(String mcpTaskId, String stage) {
        if (mcpTaskId != null) {
            McpAsyncTaskProgressHolder.clear(mcpTaskId);
        }
        if (RemoteDelegationProgressPayload.STAGE_INPUT_REQUIRED.equalsIgnoreCase(stage)
                && mcpTaskId != null) {
            McpAsyncTaskProgressDeliveryLatch.complete(mcpTaskId, stage);
        }
    }
}
