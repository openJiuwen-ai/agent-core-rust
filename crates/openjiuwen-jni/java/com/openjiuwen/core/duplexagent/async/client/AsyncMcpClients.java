/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.client;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskClientCapabilities;

import java.lang.reflect.Field;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpTool;

/**
 * Resolves the underlying {@link McpClient} from upstream {@link McpTool}
 * (private field) and casts to {@link McpTaskClientCapabilities}.
 */
public final class AsyncMcpClients {

    private static final Field MCP_CLIENT_FIELD;

    static {
        try {
            MCP_CLIENT_FIELD = McpTool.class.getDeclaredField("mcpClient");
            MCP_CLIENT_FIELD.setAccessible(true);
        } catch (NoSuchFieldException e) {
            throw new IllegalStateException("McpTool.mcpClient field not found", e);
        }
    }

    private AsyncMcpClients() {
    }

    public static McpClient resolveClient(McpTool tool) {
        if (tool == null) {
            throw ErrorHelper.buildError(StatusCode.TOOL_MCP_CLIENT_NOT_SUPPORTED, "reason", "null tool");
        }
        try {
            Object client = MCP_CLIENT_FIELD.get(tool);
            if (!(client instanceof McpClient mcpClient)) {
                throw ErrorHelper.buildError(StatusCode.TOOL_MCP_CLIENT_NOT_SUPPORTED,
                        "reason", "mcpClient field is not an McpClient");
            }
            return mcpClient;
        } catch (IllegalAccessException e) {
            throw new IllegalStateException("Cannot read McpTool.mcpClient", e);
        }
    }

    public static McpTaskClientCapabilities requireCapabilities(McpClient client) {
        if (client instanceof McpTaskClientCapabilities capabilities) {
            return capabilities;
        }
        throw ErrorHelper.buildError(StatusCode.TOOL_MCP_CLIENT_NOT_SUPPORTED,
                "reason", "MCP client does not implement McpTaskClientCapabilities: "
                        + client.getClass().getName());
    }
}

