/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import io.modelcontextprotocol.spec.McpSchema;

/**
 * Handles MCP elicitation requests while a task is in {@code input_required} state.
 */
@FunctionalInterface
public interface McpTaskInputHandler {

    McpSchema.ElicitResult handle(McpSchema.ElicitRequest request) throws Exception;
}
