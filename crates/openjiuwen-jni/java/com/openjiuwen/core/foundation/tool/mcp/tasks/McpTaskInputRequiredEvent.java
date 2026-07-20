/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import java.util.Map;

/**
 * Fired when an MCP task enters {@code input_required} during client-side polling.
 */
public record McpTaskInputRequiredEvent(
        String taskId,
        String statusMessage,
        Map<String, Object> requestedSchema) {
}
