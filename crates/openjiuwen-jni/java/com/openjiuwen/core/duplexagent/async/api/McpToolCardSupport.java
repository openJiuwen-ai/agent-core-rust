/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskToolCard;

/**
 * Layer B helpers for reading task-capable MCP tool card metadata.
 */
public final class McpToolCardSupport {

    private McpToolCardSupport() {
    }

    /**
     * Returns {@code execution.taskSupport} when the card is task-capable; otherwise {@code null}.
     */
    public static String taskSupport(McpToolCard card) {
        if (card instanceof McpTaskToolCard taskCard) {
            return taskCard.getTaskSupport();
        }
        return null;
    }
}
