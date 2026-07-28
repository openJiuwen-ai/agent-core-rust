/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.utils.SchemaUtils;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpAsyncTaskContext;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpAsyncTaskPrompts;
import com.openjiuwen.core.duplexagent.schema.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpAsyncTaskRunner;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpInputRespJsonUtil;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskInputContext;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskInputHandler;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskState;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskSupportMode;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridge;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import com.openjiuwen.core.foundation.tool.mcp.McpTool;

import com.openjiuwen.core.foundation.tool.mcp.McpClient;

import com.openjiuwen.core.foundation.tool.mcp.McpInvokeResultNormalizer;
import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;/**
 * Duplex extension of {@link McpTool} with MCP {@code _meta}, task polling, and async task support.
 */
public class DuplexMcpTool extends McpTool {

    public static final String REQUEST_META_KWARG = "mcp_request_meta";
    public static final String RESPONSE_META_SINK_KWARG = "mcp_response_meta_sink";
    public static final String MCP_ASYNC_TASK_CONTROLLER_KWARG = "_mcp_async_task_controller";
    public static final String MCP_ASYNC_TASK_SINK_KWARG = "_mcp_async_task_sink";
    public static final String MCP_ASYNC_TASK_PROMPTS_KWARG = "_mcp_async_task_prompts";
    public static final String ASYNC_TASK_ID_KEY = "async_task_id";

    private static final ExecutorService ASYNC_TASK_EXECUTOR =
            Executors.newCachedThreadPool(r -> {
                Thread t = new Thread(r, "mcp-async-task");
                t.setDaemon(true);
                return t;
            });

    private static final Logger LOG = LoggerFactory.getLogger(DuplexMcpTool.class);

    private final DuplexMcpClientCapabilities taskClient;

    public DuplexMcpTool(McpClient mcpClient, DuplexMcpToolCard card) {
        super(mcpClient, card);
        this.taskClient = DuplexMcpClients.requireCapabilities(mcpClient);
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        try {
            Map<String, Object> arguments = inputs != null ? inputs : Map.of();
            Map<String, Object> options = kwargs != null ? kwargs : Map.of();

            Map<String, Object> inputParams = card.getInputParams();
            if (inputParams != null && !inputParams.isEmpty()) {
                boolean skipValidate = Boolean.TRUE.equals(options.get("skip_inputs_validate"));
                boolean skipNoneValue = !options.containsKey("skip_none_value")
                        || Boolean.TRUE.equals(options.get("skip_none_value"));
                arguments = SchemaUtils.formatWithSchema(arguments, inputParams, false, skipValidate);
                if (skipNoneValue) {
                    Map<String, Object> cleaned = SchemaUtils.removeNoneValues(arguments);
                    arguments = cleaned != null ? cleaned : Map.of();
                }
            }
            Map<String, Object> requestMeta = resolveRequestMeta(kwargs);
            McpTaskInputHandler inputHandler = resolveTaskInputHandler(options);
            float timeout = resolveTimeout(options);

            Object rawResult;
            if (shouldUseTasks(options)) {
                Object asyncPlaceholder = maybeInvokeAsyncTask(arguments, requestMeta, kwargs, timeout);
                if (asyncPlaceholder != null) {
                    return asyncPlaceholder;
                }
                rawResult = taskClient.callToolWithTasks(
                        card.getName(), arguments, requestMeta, inputHandler, timeout);
                if (shouldFallbackToDirectCall(options, rawResult)) {
                    LOG.warn("[MCP-TASK] task call failed for tool={}, falling back to direct call: {}",
                            card.getName(), extractResultText(rawResult));
                    rawResult = callToolDirect(requestMeta, arguments, timeout);
                }
            } else {
                rawResult = callToolDirect(requestMeta, arguments, timeout);
            }

            McpInvokeResultNormalizer.Normalized normalized = McpInvokeResultNormalizer.normalize(rawResult);
            drainIntoSink(kwargs, normalized.responseMeta());
            return normalized.content();
        } catch (Exception e) {
            throw ErrorHelper.buildError(StatusCode.TOOL_MCP_EXECUTION_ERROR,
                    "reason", e.getMessage(), "method", "invoke", "card", card.toString());
        }
    }

    private Object maybeInvokeAsyncTask(
            Map<String, Object> arguments,
            Map<String, Object> requestMeta,
            Map<String, Object> kwargs,
            float timeout) {
        Controller controller = kwargsValue(kwargs, MCP_ASYNC_TASK_CONTROLLER_KWARG, Controller.class);
        McpAsyncTaskResultSink sink = kwargsValue(kwargs, MCP_ASYNC_TASK_SINK_KWARG, McpAsyncTaskResultSink.class);
        McpAsyncTaskPrompts prompts = kwargsValue(kwargs, MCP_ASYNC_TASK_PROMPTS_KWARG, McpAsyncTaskPrompts.class);
        if (controller == null || sink == null) {
            return null;
        }
        AgentSessionApi session = kwargsValue(kwargs, "session", AgentSessionApi.class);
        String sessionId = session != null ? session.getSessionId() : null;

        Optional<Map<String, Object>> inputRespOpt =
                McpInputRespJsonUtil.parseInputRespFromToolArgs(arguments);
        if (inputRespOpt.isPresent() && sessionId != null) {
            Optional<Map<String, Object>> contentOpt =
                    McpInputRespJsonUtil.tryCompletePending(inputRespOpt.get(), sessionId);
            if (contentOpt.isPresent()) {
                String mcpTaskId = McpInputRespJsonUtil.stringField(inputRespOpt.get(), "mcp_task_id");
                LOG.info("[MCP-ASYNC] input_resp short-circuit task={}, tool={}",
                        mcpTaskId, card.getName());
                return asyncPlaceholder(mcpTaskId,
                        "已将 input_resp 送回 MCP 任务 " + mcpTaskId);
            }
            LOG.warn("[MCP-ASYNC] input_resp present but no matching pending sessionId={}, tool={}",
                    sessionId, card.getName());
        }

        String placeholderTaskId = "pending-" + UUID.randomUUID();
        McpAsyncTaskContext ctx = new McpAsyncTaskContext(
                card.getName(), session, controller, placeholderTaskId, sink, prompts);
        bindDelegationBridgeIfNeeded(ctx, session);
        McpTaskState initialTask;
        try {
            initialTask = taskClient.createTask(card.getName(), arguments, requestMeta, timeout);
        } catch (Exception e) {
            LOG.error("[MCP-ASYNC] createTask failed tool={}: {}", card.getName(), e.getMessage());
            ctx.unregister();
            return null;
        }
        if (initialTask.status().isTerminal() && initialTask.finalResult() != null) {
            ctx.unregister();
            Object directContent = McpInvokeResultNormalizer.normalize(initialTask.finalResult()).content();
            return directContent != null ? directContent : Map.of("output", "", "result_type", "answer");
        }
        String mcpTaskId = initialTask.taskId();
        ctx.rebindTaskId(mcpTaskId);
        ASYNC_TASK_EXECUTOR.execute(() -> {
            try {
                McpAsyncTaskRunner.pollUntilTerminal(taskClient, initialTask, ctx, timeout);
            } finally {
                ctx.unregister();
            }
        });
        LOG.info("[MCP-ASYNC] launched task={} tool={} in background", mcpTaskId, card.getName());
        if (ctx.isDelegatedMode()) {
            String a2aTaskId = DeferredA2aHandoffSettle.currentA2aTaskId();
            if (a2aTaskId != null && !a2aTaskId.isBlank()) {
                DeferredA2aHandoffSettle.register(a2aTaskId);
            }
            return asyncHandoffPlaceholder(mcpTaskId,
                    "异步 MCP 任务已启动，进度将通过 A2A 通道送达。任务ID: " + mcpTaskId);
        }
        return asyncPlaceholder(mcpTaskId,
                "异步任务已启动，结果将通过独立通道送达。任务ID: " + mcpTaskId);
    }

    private static void bindDelegationBridgeIfNeeded(McpAsyncTaskContext ctx, AgentSessionApi session) {
        if (ctx == null || session == null) {
            return;
        }
        String sessionId = session.getSessionId();
        if (sessionId == null || !sessionId.contains(PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX)) {
            return;
        }
        String saSessionId = AsyncDelegationBridge.resolveSaSessionId(sessionId);
        String remoteAgentId = AsyncDelegationBridge.resolveRemoteAgentId(sessionId);
        if (saSessionId == null || remoteAgentId == null) {
            return;
        }
        ctx.bindDelegationBridge(AsyncDelegationBridge.builder()
                .saSessionId(saSessionId)
                .delegateSessionId(sessionId)
                .remoteAgentId(remoteAgentId)
                .a2aTaskId(DeferredA2aHandoffSettle.currentA2aTaskId())
                .build());
    }

    private static Map<String, Object> asyncHandoffPlaceholder(String taskId, String message) {
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("output", message);
        result.put("result_type", "background_delegation_handoff");
        Map<String, Object> meta = new LinkedHashMap<>();
        meta.put(ASYNC_TASK_ID_KEY, taskId);
        result.put("_meta", meta);
        return result;
    }

    private static Map<String, Object> asyncPlaceholder(String taskId, String message, boolean delegated) {
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("output", message);
        result.put("result_type", "answer");
        Map<String, Object> meta = new LinkedHashMap<>();
        meta.put(ASYNC_TASK_ID_KEY, taskId);
        if (delegated) {
            meta.put("async_in_flight", true);
        }
        result.put("_meta", meta);
        return result;
    }

    private static Map<String, Object> asyncPlaceholder(String taskId, String message) {
        return asyncPlaceholder(taskId, message, false);
    }

    @SuppressWarnings("unchecked")
    private static <T> T kwargsValue(Map<String, Object> kwargs, String key, Class<T> type) {
        if (kwargs == null) {
            return null;
        }
        Object v = kwargs.get(key);
        return type.isInstance(v) ? (T) v : null;
    }

    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        throw ErrorHelper.buildError(StatusCode.TOOL_STREAM_NOT_SUPPORTED, "card", card.toString());
    }

    public static Map<String, Object> drainResponseMetaSink(Map<String, Object> kwargs) {
        if (kwargs == null) {
            return Map.of();
        }
        Object sink = kwargs.get(RESPONSE_META_SINK_KWARG);
        if (!(sink instanceof Map<?, ?> sinkMap) || sinkMap.isEmpty()) {
            return Map.of();
        }
        Map<String, Object> copy = new LinkedHashMap<>();
        sinkMap.forEach((key, value) -> copy.put(String.valueOf(key), value));
        return Map.copyOf(copy);
    }

    @SuppressWarnings("unchecked")
    private static void drainIntoSink(Map<String, Object> kwargs, Map<String, Object> responseMeta) {
        if (kwargs == null || responseMeta == null || responseMeta.isEmpty()) {
            return;
        }
        Object sink = kwargs.get(RESPONSE_META_SINK_KWARG);
        if (sink instanceof Map<?, ?> sinkMap) {
            try {
                ((Map<String, Object>) sinkMap).putAll(responseMeta);
            } catch (UnsupportedOperationException ignored) {
                // Sink must be mutable.
            }
        }
    }

    private Object callToolDirect(
            Map<String, Object> requestMeta,
            Map<String, Object> arguments,
            float timeout) throws Exception {
        if (requestMeta == null || requestMeta.isEmpty()) {
            return taskClient.callTool(card.getName(), arguments, null, timeout);
        }
        return taskClient.callTool(card.getName(), arguments, requestMeta, timeout);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> resolveRequestMeta(Map<String, Object> kwargs) {
        if (kwargs == null || kwargs.isEmpty()) {
            return null;
        }
        Object raw = kwargs.get(REQUEST_META_KWARG);
        if (!(raw instanceof Map<?, ?> metaMap) || metaMap.isEmpty()) {
            return null;
        }
        Map<String, Object> copy = new LinkedHashMap<>();
        metaMap.forEach((key, value) -> copy.put(String.valueOf(key), value));
        return copy;
    }

    private boolean shouldUseTasks(Map<String, Object> options) {
        if (Boolean.TRUE.equals(options.get("force_mcp_tasks"))) {
            return true;
        }
        if (card instanceof DuplexMcpToolCard duplexCard) {
            McpTaskSupportMode mode = McpTaskSupportMode.fromValue(duplexCard.getTaskSupport());
            if ("media-agent-mcp".equals(duplexCard.getServerId())) {
                return true;
            }
            if (mode == McpTaskSupportMode.REQUIRED) {
                return true;
            }
            if (mode == McpTaskSupportMode.OPTIONAL) {
                return resolveTaskInputHandler(options) != null || McpTaskInputContext.handler() != null;
            }
            return false;
        }
        if (card instanceof McpToolCard mcpCard && "media-agent-mcp".equals(mcpCard.getServerId())) {
            return true;
        }
        return false;
    }

    private static McpTaskInputHandler resolveTaskInputHandler(Map<String, Object> options) {
        Object raw = options.get("mcp_task_input_handler");
        McpTaskInputHandler explicit = raw instanceof McpTaskInputHandler handler ? handler : null;
        return McpTaskInputContext.resolve(explicit, extractSessionId(options.get("session")));
    }

    private static String extractSessionId(Object sessionObj) {
        if (sessionObj instanceof AgentSessionApi agentSession) {
            return agentSession.getSessionId();
        }
        if (sessionObj instanceof Session session) {
            return session.getSessionId();
        }
        return null;
    }

    private static float resolveTimeout(Map<String, Object> options) {
        Object raw = options.get("mcp_timeout");
        if (raw instanceof Number number) {
            return number.floatValue();
        }
        return McpServerConfig.NO_TIMEOUT;
    }

    private static boolean shouldFallbackToDirectCall(Map<String, Object> options, Object result) {
        if (!Boolean.TRUE.equals(options.get("mcp_tasks_fallback"))) {
            return false;
        }
        if (!(result instanceof Map<?, ?> resultMap)) {
            return false;
        }
        return Boolean.TRUE.equals(resultMap.get("is_error"));
    }

    private static String extractResultText(Object result) {
        if (result instanceof Map<?, ?> resultMap && resultMap.get("text") != null) {
            return String.valueOf(resultMap.get("text"));
        }
        return String.valueOf(result);
    }
}



