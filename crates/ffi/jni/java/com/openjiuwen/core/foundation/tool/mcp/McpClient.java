/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Abstract MCP client interface for communicating with MCP servers.
 * <p>
 * Mirrors Python's {@code McpClient} ABC. Implementations (SSE, Stdio, etc.)
 * handle the specific transport protocols.
 */
public interface McpClient {

    /**
     * Connect to the MCP server.
     *
     * @param retryTimes number of connection retry attempts
     * @param timeout    connection timeout in seconds; use {@link McpServerConfig#NO_TIMEOUT} for no timeout
     * @return true if connection succeeded
     * @throws java.io.IOException if connection fails after all retries
     */
    boolean connect(int retryTimes, float timeout) throws java.io.IOException;

    /**
     * Connect with defaults (1 retry, no timeout).
     */
    default boolean connect() throws java.io.IOException {
        return connect(1, McpServerConfig.NO_TIMEOUT);
    }

    /**
     * Disconnect from the MCP server.
     *
     * @param timeout disconnect timeout in seconds
     * @return true if disconnection succeeded
     * @throws java.io.IOException if disconnection fails
     */
    boolean disconnect(float timeout) throws java.io.IOException;

    /**
     * Disconnect with no timeout.
     */
    default boolean disconnect() throws java.io.IOException {
        return disconnect(McpServerConfig.NO_TIMEOUT);
    }

    /**
     * List all available tools on the MCP server.
     *
     * @param timeout operation timeout in seconds
     * @return list of tool metadata
     * @throws java.io.IOException if the operation fails
     */
    List<Object> listTools(float timeout) throws java.io.IOException;

    /**
     * List tools with no timeout.
     */
    default List<Object> listTools() throws java.io.IOException {
        return listTools(McpServerConfig.NO_TIMEOUT);
    }

    /**
     * Call a tool on the MCP server.
     *
     * @param toolName  name of the tool to call
     * @param arguments arguments to pass to the tool
     * @param timeout   operation timeout in seconds
     * @return the tool execution result
     * @throws java.io.IOException if the call fails
     */
    Object callTool(String toolName, Map<String, Object> arguments, float timeout) throws java.io.IOException;

    /**
     * Call a tool with no timeout.
     */
    default Object callTool(String toolName, Map<String, Object> arguments) throws java.io.IOException {
        return callTool(toolName, arguments, McpServerConfig.NO_TIMEOUT);
    }

    /**
     * Get information about a specific tool.
     *
     * @param toolName name of the tool
     * @param timeout  operation timeout in seconds
     * @return tool info, or empty if not found
     * @throws java.io.IOException if the operation fails
     */
    Optional<Object> getToolInfo(String toolName, float timeout) throws java.io.IOException;

    /**
     * Get tool info with no timeout.
     */
    default Optional<Object> getToolInfo(String toolName) throws java.io.IOException {
        return getToolInfo(toolName, McpServerConfig.NO_TIMEOUT);
    }

    /**
     * Get the server path this client is connected to.
     */
    String getServerPath();

    /**
     * Register a listener for server-initiated tool list change notifications.
     * Must be called before {@link #connect(int, float)} when supported by the transport.
     */
    default void setToolsChangeListener(McpToolsChangeListener listener) {
    }
}
