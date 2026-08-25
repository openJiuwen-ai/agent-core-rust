/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskState;

import io.modelcontextprotocol.spec.McpSchema;

import java.util.Map;

/**
 * Optional MCP client extensions for step-wise task RPC.
 * <p>
 * Implemented on the Rust backend by {@link com.openjiuwen.jni.JniMcpClient}
 * (task payload construction / state parsing sunk to the Rust McpTaskClient,
 * transport via native {@code sendCustomRequest}); upstream {@link McpClient}
 * does not declare these methods so extension code uses this interface instead of modifying core.
 */
public interface McpTaskClientCapabilities {

    /**
     * Call a tool with optional request {@code _meta}.
     */
    Object callTool(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            float timeout) throws Exception;

    McpTaskState createTask(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            float timeout) throws Exception;

    McpTaskState getTask(String taskId) throws Exception;

    McpTaskState submitTaskResult(String taskId, Map<String, Object> responsePayload) throws Exception;

    McpSchema.CallToolResult fetchFinalResult(String taskId) throws Exception;
}
