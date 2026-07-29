/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskClientCapabilities;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskRpcSteps;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskState;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import io.modelcontextprotocol.spec.McpSchema;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Duplex capabilities adapter backed by the Rust MCP kernel.
 *
 * <p>Implements {@link McpTaskClientCapabilities} by delegating each JSON-RPC
 * send to the underlying {@link McpClient}'s {@code sendCustomRequest} method
 * (added by agent-core-rust — routes through the rmcp peer). Task payload
 * construction and state parsing reuse {@link McpTaskJsonRpc}'s package-private
 * builders, so the wire shape is identical to the Java SDK path
 * ({@link com.openjiuwen.core.foundation.tool.mcp.client.SdkMcpClient}).
 */
public final class RustTaskMcpClient implements McpClient, McpTaskClientCapabilities {

    private static final Logger LOG = LoggerFactory.getLogger(RustTaskMcpClient.class);

    /** Default no-timeout sentinel mirroring {@link McpServerConfig#NO_TIMEOUT}. */
    private static final float NO_TIMEOUT = -1.0f;

    private static final long DEFAULT_TASK_TTL_MS = McpTaskRpcSteps.DEFAULT_TASK_TTL_MS;

    private final McpClient rust;

    /** Cached {@code sendCustomRequest} method (resolved once per client class). */
    private final Method sendCustomRequestMethod;

    public RustTaskMcpClient(McpClient rust) {
        this.rust = rust;
        this.sendCustomRequestMethod = resolveSendCustomRequest(rust);
    }

    private static Method resolveSendCustomRequest(McpClient client) {
        if (client == null) {
            throw new IllegalArgumentException("rust McpClient must not be null");
        }
        try {
            Class<?> cls = client.getClass();
            while (cls != null) {
                try {
                    Method m = cls.getDeclaredMethod(
                            "sendCustomRequest", String.class, Map.class, float.class);
                    m.setAccessible(true);
                    return m;
                } catch (NoSuchMethodException ignored) {
                    cls = cls.getSuperclass();
                }
            }
            throw new IllegalStateException(
                    "Underlying McpClient " + client.getClass().getName()
                            + " does not expose sendCustomRequest(String, Map, float) — "
                            + "is this running against agent-core-rust?");
        } catch (SecurityException e) {
            throw new IllegalStateException(
                    "Cannot access sendCustomRequest on " + client.getClass().getName(), e);
        }
    }

    @Override
    public boolean connect(int retryTimes, float timeout) throws Exception {
        return rust.connect(retryTimes, timeout);
    }

    @Override
    public boolean disconnect(float timeout) throws Exception {
        return rust.disconnect(timeout);
    }

    @Override
    public List<Object> listTools(float timeout) throws Exception {
        return rust.listTools(timeout);
    }

    @Override
    public Object callTool(String toolName, Map<String, Object> arguments, float timeout) throws Exception {
        return rust.callTool(toolName, arguments, timeout);
    }

    @Override
    public Optional<Object> getToolInfo(String toolName, float timeout) throws Exception {
        return rust.getToolInfo(toolName, timeout);
    }

    @Override
    public String getServerPath() {
        return rust.getServerPath();
    }

    @Override
    @SuppressWarnings("unchecked")
    public Object callTool(String toolName, Map<String, Object> arguments,
                           Map<String, Object> meta, float timeout) throws Exception {
        Map<String, Object> params = McpTaskRpcSteps.taskToolCallParams(
                toolName, arguments, meta);
        Map<String, Object> response = send("tools/call", params, timeout);
        if (McpTaskRpcSteps.isDirectToolResult(response)) {
            return response;
        }
        McpTaskState state = McpTaskRpcSteps.parseTaskState(response);
        return state.finalResult();
    }

    @Override
    public McpTaskState createTask(String toolName, Map<String, Object> arguments,
                                   Map<String, Object> meta, float timeout) throws Exception {
        Map<String, Object> params = McpTaskRpcSteps.taskToolCallParams(
                toolName, arguments, meta);
        Map<String, Object> response = send("tools/call", params, timeout);
        if (McpTaskRpcSteps.isDirectToolResult(response)) {
            return McpTaskRpcSteps.directToolResultAsCompletedState(response);
        }
        return McpTaskRpcSteps.parseTaskState(response);
    }

    @Override
    public McpTaskState getTask(String taskId) throws Exception {
        Map<String, Object> response = send("tasks/get",
                McpTaskRpcSteps.getTaskParams(taskId), NO_TIMEOUT);
        return McpTaskRpcSteps.parseTaskState(response);
    }

    @Override
    public McpTaskState submitTaskResult(String taskId, Map<String, Object> responsePayload) throws Exception {
        send("tasks/update",
                McpTaskRpcSteps.taskUpdateParams(taskId, responsePayload), NO_TIMEOUT);
        return getTask(taskId);
    }

    @Override
    public McpSchema.CallToolResult fetchFinalResult(String taskId) throws Exception {
        Map<String, Object> response = send("tasks/result",
                McpTaskRpcSteps.taskResultParams(taskId), NO_TIMEOUT);
        return McpTaskRpcSteps.toCallToolResult(response);
    }

    private Map<String, Object> send(String method, Map<String, Object> params, float timeout)
            throws Exception {
        Object result;
        try {
            result = sendCustomRequestMethod.invoke(rust, method, params, timeout);
        } catch (InvocationTargetException e) {
            Throwable cause = e.getCause();
            if (cause instanceof Exception ex) {
                throw ex;
            }
            throw e;
        }
        if (result == null) {
            return Map.of();
        }
        if (result instanceof Map<?, ?> map) {
            return McpTaskRpcSteps.toPlainMap(map);
        }
        return McpTaskRpcSteps.toPlainMap(result);
    }
}
