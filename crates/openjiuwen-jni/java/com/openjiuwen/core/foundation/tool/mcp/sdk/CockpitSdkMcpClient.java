/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.sdk;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.foundation.tool.mcp.CockpitMcpClientCapabilities;
import com.openjiuwen.core.foundation.tool.mcp.CockpitMcpToolCard;
import com.openjiuwen.core.foundation.tool.mcp.CockpitMcpToolCards;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpElicitSupport;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskInputContext;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskInputHandler;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskMetadata;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskPoller;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskRpcSteps;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskState;
import io.modelcontextprotocol.client.McpSyncClient;
import io.modelcontextprotocol.client.transport.HttpClientSseClientTransport;
import io.modelcontextprotocol.client.transport.HttpClientStreamableHttpTransport;
import io.modelcontextprotocol.spec.McpClientTransport;
import io.modelcontextprotocol.spec.McpSchema;

import java.net.http.HttpRequest;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.atomic.AtomicReference;
import java.util.concurrent.locks.ReentrantLock;

/**
 * Official SDK MCP client for {@code streamable_http} and {@code sse} transports,
 * with task RPC capabilities for the cockpit extension layer.
 */
public final class CockpitSdkMcpClient implements McpClient, CockpitMcpClientCapabilities {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final McpServerConfig config;
    private McpSyncClient client;
    private final AtomicReference<McpTaskInputHandler> activeElicitationHandler = new AtomicReference<>();
    private final ReentrantLock taskCallLock = new ReentrantLock();

    public CockpitSdkMcpClient(McpServerConfig config) {
        this.config = config;
    }

    @Override
    public boolean connect(int retryTimes, float timeout) throws Exception {
        if (client != null) {
            return true;
        }
        McpClientTransport transport = createTransport();
        client = io.modelcontextprotocol.client.McpClient.sync(transport).build();
        client.initialize();
        return true;
    }

    @Override
    public boolean disconnect(float timeout) throws Exception {
        if (client == null) {
            return true;
        }
        client.closeGracefully();
        client = null;
        return true;
    }

    @Override
    public List<Object> listTools(float timeout) throws Exception {
        List<Object> results = new ArrayList<>();
        for (McpSchema.Tool tool : requireClient().listTools().tools()) {
            String taskSupport = resolveTaskSupport(tool);
            CockpitMcpToolCard card = new CockpitMcpToolCard();
            card.setName(tool.name());
            card.setDescription(tool.description());
            card.setServerName(config.getServerName());
            card.setServerId(config.getServerId());
            card.setInputParams(toInputParams(tool.inputSchema()));
            card.setTaskSupport(taskSupport);
            CockpitMcpToolCards.registerTaskSupport(
                    com.openjiuwen.core.runner.resourcemanager.ToolMgr.generateMcpToolId(
                            config.getServerId(), config.getServerName(), tool.name()),
                    taskSupport);
            results.add(card);
        }
        return results;
    }

    @Override
    public Object callTool(String toolName, Map<String, Object> arguments, float timeout) throws Exception {
        return callTool(toolName, arguments, null, timeout);
    }

    @Override
    public Object callTool(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            float timeout) throws Exception {
        Map<String, Object> normalizedArguments = arguments == null ? Map.of() : arguments;
        McpSchema.CallToolRequest request = buildCallToolRequest(toolName, normalizedArguments, meta);
        McpSchema.CallToolResult result = requireClient().callTool(request);
        return SdkMcpToolResultMapper.map(toolName, result);
    }

    @Override
    public Object callToolWithTasks(
            String toolName,
            Map<String, Object> arguments,
            McpTaskInputHandler inputHandler,
            float timeout) throws Exception {
        return callToolWithTasks(toolName, arguments, null, inputHandler, timeout);
    }

    @Override
    public Object callToolWithTasks(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            McpTaskInputHandler inputHandler,
            float timeout) throws Exception {
        Map<String, Object> normalizedArguments = arguments == null ? Map.of() : arguments;
        McpTaskInputHandler effectiveHandler = inputHandler != null ? inputHandler : McpTaskInputContext.handler();
        if (effectiveHandler == null) {
            effectiveHandler = request -> McpElicitSupport.decline();
        }
        taskCallLock.lock();
        McpTaskInputHandler previousHandler = activeElicitationHandler.getAndSet(effectiveHandler);
        try {
            McpSchema.CallToolResult result = McpTaskPoller.callToolWithTasks(
                    requireClient(),
                    toolName,
                    normalizedArguments,
                    meta,
                    effectiveHandler,
                    timeout);
            return SdkMcpToolResultMapper.map(toolName, result);
        } finally {
            activeElicitationHandler.set(previousHandler);
            taskCallLock.unlock();
        }
    }

    @Override
    public McpTaskState createTask(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            float timeout) throws Exception {
        taskCallLock.lock();
        try {
            return McpTaskRpcSteps.createTask(
                    requireClient(), toolName, arguments == null ? Map.of() : arguments, meta);
        } finally {
            taskCallLock.unlock();
        }
    }

    @Override
    public McpTaskState getTask(String taskId) throws Exception {
        taskCallLock.lock();
        try {
            return McpTaskRpcSteps.getTask(requireClient(), taskId);
        } finally {
            taskCallLock.unlock();
        }
    }

    @Override
    public McpTaskState submitTaskResult(String taskId, Map<String, Object> responsePayload) throws Exception {
        taskCallLock.lock();
        try {
            McpTaskRpcSteps.submitTaskUpdate(requireClient(), taskId, responsePayload);
            return McpTaskRpcSteps.getTask(requireClient(), taskId);
        } finally {
            taskCallLock.unlock();
        }
    }

    @Override
    public McpSchema.CallToolResult fetchFinalResult(String taskId) throws Exception {
        taskCallLock.lock();
        try {
            McpTaskState task = McpTaskRpcSteps.getTask(requireClient(), taskId);
            return McpTaskRpcSteps.fetchFinalResult(requireClient(), task);
        } finally {
            taskCallLock.unlock();
        }
    }

    @Override
    public Optional<Object> getToolInfo(String toolName, float timeout) throws Exception {
        for (Object tool : listTools(timeout)) {
            if (tool instanceof CockpitMcpToolCard card && toolName.equals(card.getName())) {
                return Optional.of(card);
            }
        }
        return Optional.empty();
    }

    @Override
    public String getServerPath() {
        return config.getServerPath();
    }

    private McpClientTransport createTransport() {
        CockpitSdkTransportSupport.ParsedHttpTransportTarget target =
                CockpitSdkTransportSupport.parseHttpTarget(config.getServerPath());
        HttpRequest.Builder requestBuilder = HttpRequest.newBuilder();
        if (config.getAuthHeaders() != null) {
            for (Map.Entry<String, String> entry : config.getAuthHeaders().entrySet()) {
                requestBuilder.header(entry.getKey(), entry.getValue());
            }
        }
        String endpoint = CockpitSdkTransportSupport.withAuthQuery(
                target.endpoint(), config.getAuthQueryParams());
        return switch (CockpitSdkTransportSupport.normalizeClientType(config.getClientType())) {
            case "sse" -> HttpClientSseClientTransport.builder(target.baseUri())
                    .sseEndpoint(endpoint)
                    .requestBuilder(requestBuilder)
                    .build();
            case "streamable_http" -> HttpClientStreamableHttpTransport.builder(target.baseUri())
                    .endpoint(endpoint)
                    .requestBuilder(requestBuilder)
                    .build();
            default -> throw new IllegalArgumentException(
                    "CockpitSdkMcpClient does not support client type: " + config.getClientType());
        };
    }

    private McpSyncClient requireClient() {
        if (client == null) {
            throw new IllegalStateException("MCP client is not connected: " + config.getServerPath());
        }
        return client;
    }

    private static McpSchema.CallToolRequest buildCallToolRequest(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta) {
        if (meta == null || meta.isEmpty()) {
            return new McpSchema.CallToolRequest(toolName, arguments);
        }
        return McpSchema.CallToolRequest.builder()
                .name(toolName)
                .arguments(arguments)
                .meta(meta)
                .build();
    }

    private static String resolveTaskSupport(McpSchema.Tool tool) {
        Map<String, Object> toolMap = MAPPER.convertValue(tool, new TypeReference<>() {
        });
        return McpTaskMetadata.taskSupportFromToolMap(toolMap).name().toLowerCase(Locale.ROOT);
    }

    private static Map<String, Object> toInputParams(Object inputSchema) {
        if (inputSchema == null) {
            return Map.of();
        }
        Map<String, Object> converted = MAPPER.convertValue(inputSchema, new TypeReference<>() {
        });
        return converted == null ? Map.of() : new LinkedHashMap<>(converted);
    }
}
