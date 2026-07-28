/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp.sdk;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.mcp.DuplexMcpClientCapabilities;
import com.openjiuwen.core.duplexagent.mcp.DuplexMcpToolCard;
import com.openjiuwen.core.duplexagent.mcp.DuplexMcpToolCards;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.McpTransportFailures;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpElicitSupport;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskInputContext;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskInputHandler;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskMetadata;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskPoller;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskRpcSteps;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskState;
import io.modelcontextprotocol.client.McpSyncClient;
import io.modelcontextprotocol.client.transport.HttpClientSseClientTransport;
import io.modelcontextprotocol.client.transport.HttpClientStreamableHttpTransport;
import io.modelcontextprotocol.spec.McpClientTransport;
import io.modelcontextprotocol.spec.McpSchema;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.net.http.HttpRequest;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.Callable;
import java.util.concurrent.atomic.AtomicReference;
import java.util.concurrent.locks.ReentrantLock;
import java.util.function.Supplier;

/**
 * Official SDK MCP client for {@code streamable_http} and {@code sse} transports,
 * with task RPC capabilities for the duplex extension layer.
 */
public final class DuplexSdkMcpClient implements McpClient, DuplexMcpClientCapabilities {

    private static final Logger LOG = LoggerFactory.getLogger(DuplexSdkMcpClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final int RECONNECT_CONNECT_ATTEMPTS = 3;
    private static final long BACKOFF_BASE_MS = 200L;
    private static final long BACKOFF_MAX_MS = 5_000L;
    /**
     * Default MCP SDK request timeout. Was 5s — too short for tools that call external APIs
     * (e.g. Tavily wiki_search often needs ~8–20s for search+extract).
     * Override via {@code openjiuwen.mcp.request-timeout-seconds} or MCP config
     * {@code params.request_timeout_seconds}.
     */
    private static final Duration DEFAULT_REQUEST_TIMEOUT = Duration.ofSeconds(45);

    private final McpServerConfig config;
    private final Runnable onReconnect;
    private final ReentrantLock clientLock = new ReentrantLock();
    private final AtomicReference<McpTaskInputHandler> activeElicitationHandler = new AtomicReference<>();

    private McpSyncClient client;
    /** Test hook: when set, {@link #buildAndInitializeClient()} delegates here instead of opening HTTP. */
    Supplier<McpSyncClient> syncClientFactory;

    public DuplexSdkMcpClient(McpServerConfig config) {
        this(config, () -> {});
    }

    public DuplexSdkMcpClient(McpServerConfig config, Runnable onReconnect) {
        this.config = config;
        this.onReconnect = onReconnect != null ? onReconnect : () -> {};
    }

    @Override
    public boolean connect(int retryTimes, float timeout) throws Exception {
        clientLock.lock();
        try {
            if (client != null) {
                return true;
            }
            establishConnection(Math.max(1, retryTimes));
            return true;
        } finally {
            clientLock.unlock();
        }
    }

    @Override
    public boolean disconnect(float timeout) throws Exception {
        clientLock.lock();
        try {
            disconnectInternal();
            return true;
        } finally {
            clientLock.unlock();
        }
    }

    @Override
    public List<Object> listTools(float timeout) throws Exception {
        return withClientLock(() -> withReconnect(() -> listToolsOnce(timeout)));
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
        // Non-idempotent tools may execute twice if the server applied the call but the response was lost.
        return withClientLock(() -> withReconnect(
                () -> callToolOnce(toolName, normalizedArguments, meta),
                () -> assertToolStillPresent(toolName, timeout)));
    }

    /**
     * NOTE: Sync MCP Tasks ({@code callToolWithTasks} → {@link McpTaskPoller}) bypasses {@code withReconnect}.
     * MCP server restart during poll may fail without automatic reconnect/retry.
     * Prefer async {@link #createTask} + {@code McpAsyncTaskRunner}; {@link #getTask} /
     * {@link #submitTaskResult} use {@code withReconnect}.
     */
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
        clientLock.lock();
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
            clientLock.unlock();
        }
    }

    @Override
    public McpTaskState createTask(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            float timeout) throws Exception {
        return withClientLock(() -> withReconnect(
                () -> McpTaskRpcSteps.createTask(
                        requireClient(), toolName, arguments == null ? Map.of() : arguments, meta)));
    }

    @Override
    public McpTaskState getTask(String taskId) throws Exception {
        return withClientLock(() -> withReconnect(
                () -> McpTaskRpcSteps.getTask(requireClient(), taskId)));
    }

    @Override
    public McpTaskState submitTaskResult(String taskId, Map<String, Object> responsePayload) throws Exception {
        return withClientLock(() -> withReconnect(() -> {
            McpTaskRpcSteps.submitTaskUpdate(requireClient(), taskId, responsePayload);
            return McpTaskRpcSteps.getTask(requireClient(), taskId);
        }));
    }

    @Override
    public McpSchema.CallToolResult fetchFinalResult(String taskId) throws Exception {
        return withClientLock(() -> withReconnect(() -> {
            McpTaskState task = McpTaskRpcSteps.getTask(requireClient(), taskId);
            return McpTaskRpcSteps.fetchFinalResult(requireClient(), task);
        }));
    }

    /**
     * NOTE: delegates to {@link #listTools(float)}; nested {@code withReconnect} is acceptable —
     * low call volume and no {@code listToolsUnchecked} split required for this release.
     */
    @Override
    public Optional<Object> getToolInfo(String toolName, float timeout) throws Exception {
        for (Object tool : listTools(timeout)) {
            if (tool instanceof DuplexMcpToolCard card && toolName.equals(card.getName())) {
                return Optional.of(card);
            }
        }
        return Optional.empty();
    }

    @Override
    public String getServerPath() {
        return config.getServerPath();
    }

    void setSyncClientFactoryForTesting(Supplier<McpSyncClient> syncClientFactory) {
        this.syncClientFactory = syncClientFactory;
    }

    private List<Object> listToolsOnce(float timeout) throws Exception {
        List<Object> results = new ArrayList<>();
        for (McpSchema.Tool tool : requireClient().listTools().tools()) {
            String taskSupport = resolveTaskSupport(tool);
            DuplexMcpToolCard card = new DuplexMcpToolCard();
            card.setName(tool.name());
            card.setDescription(tool.description());
            card.setServerName(config.getServerName());
            card.setServerId(config.getServerId());
            card.setInputParams(toInputParams(tool.inputSchema()));
            card.setTaskSupport(taskSupport);
            DuplexMcpToolCards.registerTaskSupport(
                    com.openjiuwen.core.runner.resourcemanager.ToolMgr.generateMcpToolId(
                            config.getServerId(), config.getServerName(), tool.name()),
                    taskSupport);
            results.add(card);
        }
        return results;
    }

    private Object callToolOnce(
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta) throws Exception {
        McpSchema.CallToolRequest request = buildCallToolRequest(toolName, arguments, meta);
        McpSchema.CallToolResult result = requireClient().callTool(request);
        return SdkMcpToolResultMapper.map(toolName, result);
    }

    private void assertToolStillPresent(String toolName, float timeout) throws Exception {
        if (!toolExists(listToolsOnce(timeout), toolName)) {
            throw new IllegalStateException("Tool not found after MCP reconnect: " + toolName);
        }
    }

    private static boolean toolExists(List<Object> tools, String toolName) {
        for (Object tool : tools) {
            if (tool instanceof DuplexMcpToolCard card && toolName.equals(card.getName())) {
                return true;
            }
        }
        return false;
    }

    /**
     * Reconnect after a transport failure, then retry the RPC once.
     * {@code beforeRetry} runs after reconnect and before the second attempt (e.g. callTool precheck).
     */
    private <T> T withReconnect(Callable<T> action) throws Exception {
        return withReconnect(action, null);
    }

    private <T> T withReconnect(Callable<T> action, BeforeRetryHook beforeRetry) throws Exception {
        try {
            return action.call();
        } catch (Exception e) {
            if (!McpTransportFailures.isConnectionFailure(e)) {
                throw e;
            }
            LOG.warn("[MCP-RECONNECT] transport failure on serverId={}, path={}: {}",
                    config.getServerId(), config.getServerPath(), e.toString());
            reconnectInternal();
            if (beforeRetry != null) {
                beforeRetry.run();
            }
            return action.call();
        }
    }

    @FunctionalInterface
    private interface BeforeRetryHook {
        void run() throws Exception;
    }

    private void reconnectInternal() throws Exception {
        disconnectInternal();
        establishConnection(RECONNECT_CONNECT_ATTEMPTS);
        // Disabled: wired in DuplexMcpClientRegistrar to ResourceMgr.markMcpToolServerNeedsRefresh
        // (openjiuwen agent-core-java 147d07f12f). Re-enable together with Registrar wiring.
        // onReconnect.run();
    }

    private void establishConnection(int retryTimes) throws Exception {
        Exception lastFailure = null;
        int attempts = Math.max(1, retryTimes);
        for (int attempt = 0; attempt < attempts; attempt++) {
            try {
                client = buildAndInitializeClient();
                return;
            } catch (Exception e) {
                lastFailure = e;
                disconnectInternal();
                if (attempt < attempts - 1) {
                    sleepBackoff(attempt);
                }
            }
        }
        if (lastFailure != null) {
            throw lastFailure;
        }
        throw new IllegalStateException("MCP connect failed without exception: " + config.getServerPath());
    }

    private McpSyncClient buildAndInitializeClient() throws Exception {
        if (syncClientFactory != null) {
            McpSyncClient created = syncClientFactory.get();
            if (created == null) {
                throw new IllegalStateException("syncClientFactory returned null");
            }
            return created;
        }
        McpClientTransport transport = createTransport();
        Duration requestTimeout = resolveRequestTimeout();
        LOG.info("[MCP] SDK requestTimeout={}s serverId={} path={}",
                requestTimeout.toSeconds(), config.getServerId(), config.getServerPath());
        McpSyncClient created = io.modelcontextprotocol.client.McpClient.sync(transport)
                .requestTimeout(requestTimeout)
                .build();
        created.initialize();
        return created;
    }

    private Duration resolveRequestTimeout() {
        Duration fromParams = durationFromSeconds(paramValue("request_timeout_seconds"));
        if (fromParams != null) {
            return fromParams;
        }
        Duration fromProperty = durationFromSeconds(
                System.getProperty("openjiuwen.mcp.request-timeout-seconds"));
        if (fromProperty != null) {
            return fromProperty;
        }
        return DEFAULT_REQUEST_TIMEOUT;
    }

    private Object paramValue(String key) {
        Map<String, Object> params = config.getParams();
        if (params == null || key == null) {
            return null;
        }
        return params.get(key);
    }

    private static Duration durationFromSeconds(Object raw) {
        if (raw == null) {
            return null;
        }
        try {
            long seconds = Long.parseLong(String.valueOf(raw).trim());
            if (seconds <= 0) {
                return null;
            }
            return Duration.ofSeconds(seconds);
        } catch (NumberFormatException ignored) {
            return null;
        }
    }

    private void disconnectInternal() throws Exception {
        if (client == null) {
            return;
        }
        try {
            client.closeGracefully();
        } finally {
            client = null;
        }
    }

    private static void sleepBackoff(int attemptIndex) throws InterruptedException {
        long delayMs = Math.min(BACKOFF_MAX_MS, BACKOFF_BASE_MS * (1L << attemptIndex));
        Thread.sleep(delayMs);
    }

    private <T> T withClientLock(Callable<T> action) throws Exception {
        clientLock.lock();
        try {
            return action.call();
        } finally {
            clientLock.unlock();
        }
    }

    private McpClientTransport createTransport() {
        DuplexSdkTransportSupport.ParsedHttpTransportTarget target =
                DuplexSdkTransportSupport.parseHttpTarget(config.getServerPath());
        HttpRequest.Builder requestBuilder = HttpRequest.newBuilder();
        if (config.getAuthHeaders() != null) {
            for (Map.Entry<String, String> entry : config.getAuthHeaders().entrySet()) {
                requestBuilder.header(entry.getKey(), entry.getValue());
            }
        }
        String endpoint = DuplexSdkTransportSupport.withAuthQuery(
                target.endpoint(), config.getAuthQueryParams());
        return switch (DuplexSdkTransportSupport.normalizeClientType(config.getClientType())) {
            case "sse" -> HttpClientSseClientTransport.builder(target.baseUri())
                    .sseEndpoint(endpoint)
                    .requestBuilder(requestBuilder)
                    .build();
            case "streamable_http" -> HttpClientStreamableHttpTransport.builder(target.baseUri())
                    .endpoint(endpoint)
                    .requestBuilder(requestBuilder)
                    .build();
            default -> throw new IllegalArgumentException(
                    "DuplexSdkMcpClient does not support client type: " + config.getClientType());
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
