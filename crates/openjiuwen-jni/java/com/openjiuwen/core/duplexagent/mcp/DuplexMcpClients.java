/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;

import java.lang.reflect.Field;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpTool;

/**
 * Resolves the underlying {@link McpClient} from upstream {@link McpTool}
 * (private field) and casts to {@link DuplexMcpClientCapabilities}.
 */
public final class DuplexMcpClients {

    private static final Field MCP_CLIENT_FIELD;

    static {
        try {
            MCP_CLIENT_FIELD = McpTool.class.getDeclaredField("mcpClient");
            MCP_CLIENT_FIELD.setAccessible(true);
        } catch (NoSuchFieldException e) {
            throw new IllegalStateException("McpTool.mcpClient field not found", e);
        }
    }

    private DuplexMcpClients() {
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

    public static DuplexMcpClientCapabilities requireCapabilities(McpClient client) {
        if (client instanceof DuplexMcpClientCapabilities capabilities) {
            return capabilities;
        }
        throw ErrorHelper.buildError(StatusCode.TOOL_MCP_CLIENT_NOT_SUPPORTED,
                "reason", "MCP client does not implement DuplexMcpClientCapabilities: "
                        + client.getClass().getName());
    }
}

