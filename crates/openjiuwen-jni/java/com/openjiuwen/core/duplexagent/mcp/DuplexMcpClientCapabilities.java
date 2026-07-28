/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp;

import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskInputHandler;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskState;

import io.modelcontextprotocol.spec.McpSchema;

import java.util.Map;

/**
 * Optional MCP client extensions for task-augmented tool calls and step-wise task RPC.
 * <p>
 * Implemented by extension {@code DuplexSdkMcpClient}; upstream {@link McpClient}
 * does not declare these methods so extension code uses this interface instead of modifying core.
 */
public interface DuplexMcpClientCapabilities {

    /**
     * Call a tool with optional request {@code _meta}.
     */
    Object callTool(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            float timeout) throws Exception;

    /**
     * Synchronous task-aware tool call (blocks until terminal).
     */
    default Object callToolWithTasks(
            String toolName,
            Map<String, Object> arguments,
            McpTaskInputHandler inputHandler,
            float timeout) throws Exception {
        return callToolWithTasks(toolName, arguments, null, inputHandler, timeout);
    }

    Object callToolWithTasks(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            McpTaskInputHandler inputHandler,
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
