/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.singleagent.interrupt.ToolInterruptException;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.RailExecutor;
import com.openjiuwen.core.singleagent.rail.ToolCallInputsWithMeta;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.session.SessionContextHolder;
import com.openjiuwen.core.workflow.WorkflowCard;
import com.openjiuwen.jni.JniDuplexReActAgent;

import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.AbilityManager.ToolExecutionEntry;

import com.openjiuwen.core.singleagent.AbilityExecutionError;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
import com.fasterxml.jackson.core.JsonProcessingException;
/**
 * Duplex {@link AbilityManager} with optional parallel tool execution per batch.
 */
public class DuplexAbilityManager extends AbilityManager {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private boolean parallelToolExecutionEnabled;
    private McpAsyncTaskResultSink mcpAsyncTaskResultSink;

    public void setMcpAsyncTaskResultSink(McpAsyncTaskResultSink sink) {
        this.mcpAsyncTaskResultSink = sink;
    }

    public McpAsyncTaskResultSink getMcpAsyncTaskResultSink() {
        return mcpAsyncTaskResultSink;
    }

    // MCP async-task prompt config now lives in the rust ability manager
    // (see JniDuplexReActAgent.setDelegateResumeHintTemplate); the Java DTO
    // McpAsyncTaskPromptConfig and its setters were removed.

    public boolean isParallelToolExecutionEnabled() {
        return parallelToolExecutionEnabled;
    }

    public void setParallelToolExecutionEnabled(boolean parallelToolExecutionEnabled) {
        this.parallelToolExecutionEnabled = parallelToolExecutionEnabled;
    }

    /**
     * LLM APIs require unique tool names. MCP tools may appear twice when cached in {@code tools}
     * and re-loaded from {@code mcpServers} in the same {@link #listToolInfo} call.
     */
    @Override
    public List<ToolInfo> listToolInfo() {
        return dedupeToolInfosByName(super.listToolInfo());
    }

    @Override
    public List<ToolInfo> listToolInfo(List<String> names, String mcpServerName) {
        return dedupeToolInfosByName(super.listToolInfo(names, mcpServerName));
    }

    private static List<ToolInfo> dedupeToolInfosByName(List<ToolInfo> tools) {
        if (tools == null || tools.isEmpty()) {
            return tools == null ? List.of() : tools;
        }
        Map<String, ToolInfo> unique = new LinkedHashMap<>();
        for (ToolInfo tool : tools) {
            if (tool == null || tool.getName() == null || tool.getName().isBlank()) {
                continue;
            }
            ToolInfo existing = unique.get(tool.getName());
            if (existing == null || toolInfoSchemaRichness(tool) > toolInfoSchemaRichness(existing)) {
                unique.put(tool.getName(), tool);
            }
        }
        return new ArrayList<>(unique.values());
    }

    private static int toolInfoSchemaRichness(ToolInfo tool) {
        return toolInfoSchemaRichness(tool == null ? null : tool.getParameters());
    }

    private static int toolInfoSchemaRichness(Map<String, Object> parameters) {
        if (parameters == null || parameters.isEmpty()) {
            return 0;
        }
        Object properties = parameters.get("properties");
        if (properties instanceof Map<?, ?> map) {
            return map.size();
        }
        return parameters.size();
    }

    @Override
    public List<ToolExecutionEntry> execute(
            AgentCallbackContext ctx,
            Object toolCall,
            Session session,
            String tag
    ) {
        JniDuplexReActAgent sink = this.jniAgent;
        if (sink != null) {
            List<ToolExecutionEntry> viaRust =
                    tryExecuteViaRust(sink, toolCall, session, tag);
            if (viaRust != null) {
                return viaRust;
            }
        }
        List<ToolCall> toolCalls = normalizeToolCalls(toolCall);
        if (toolCalls.isEmpty()) {
            return List.of();
        }

        if (parallelToolExecutionEnabled) {
            if (toolCalls.size() == 1) {
                return List.of(executeOneToolCall(ctx, toolCalls.get(0), session, tag));
            }

            return executeInParallel(ctx, toolCalls, session, tag);
        }

        List<ToolExecutionEntry> finalResults = new ArrayList<>();
        for (ToolCall singleToolCall : toolCalls) {
            finalResults.add(executeOneToolCallSequential(ctx, singleToolCall, session, tag));
        }
        return finalResults;
    }

    /** 并行执行一批工具调用；用固定大小线程池，线程数=本批工具数。 */
    private List<ToolExecutionEntry> executeInParallel(AgentCallbackContext ctx, List<ToolCall> toolCalls,
            Session session, String tag) {
        List<ToolExecutionEntry> finalResults = new ArrayList<>(
                Collections.nCopies(toolCalls.size(), null));
        ExecutorService executor = Executors.newFixedThreadPool(toolCalls.size(), r -> {
            Thread thread = java.util.concurrent.Executors.defaultThreadFactory().newThread(r);
            thread.setDaemon(true);
            thread.setUncaughtExceptionHandler((failedThread, failure) ->
                    com.openjiuwen.core.common.logging.Loggers.AGENT.error(
                            "uncaught exception in " + failedThread.getName() + ": " + failure));
            return thread;
        });
        try {
            List<Future<?>> futures = new ArrayList<>(toolCalls.size());
            for (int index = 0; index < toolCalls.size(); index++) {
                int slot = index;
                ToolCall singleToolCall = toolCalls.get(slot);
                futures.add(executor.submit(() ->
                        finalResults.set(slot, executeOneToolCall(ctx, singleToolCall, session, tag))));
            }
            for (Future<?> future : futures) {
                future.get();
            }
        } catch (InterruptedException interrupted) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(
                    com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Parallel tool execution interrupted", null, interrupted, java.util.Map.of());
        } catch (ExecutionException e) {
            throw parallelFailure(e);
        } finally {
            shutdownParallelExecutor(executor);
        }
        return finalResults;
    }

    /** 把线程池的执行异常还原成调用方能理解的异常。 */
    private static RuntimeException parallelFailure(ExecutionException e) {
        Throwable cause = e.getCause() != null ? e.getCause() : e;
        if (cause instanceof RuntimeException runtimeException) {
            return runtimeException;
        }
        if (cause instanceof Exception exception) {
            return com.openjiuwen.core.common.exception.ErrorHelper.buildError(
                    com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Parallel tool execution failed", null, exception, java.util.Map.of());
        }
        return com.openjiuwen.core.common.exception.ErrorHelper.buildError(
                com.openjiuwen.core.common.exception.StatusCode.ERROR,
                "Parallel tool execution failed", null, cause, java.util.Map.of());
    }


    private ToolExecutionEntry executeOneToolCallSequential(
            AgentCallbackContext ctx,
            ToolCall singleToolCall,
            Session session,
            String tag
    ) {
        return runSingleToolCall(
                ctx,
                buildToolContext(ctx, singleToolCall, session, ctx.getExtra()),
                singleToolCall,
                session,
                tag
        );
    }

    private ToolExecutionEntry executeOneToolCall(
            AgentCallbackContext ctx,
            ToolCall singleToolCall,
            Session session,
            String tag
    ) {
        return runSingleToolCall(
                ctx,
                buildToolContext(ctx, singleToolCall, session, copyExtra(ctx.getExtra())),
                singleToolCall,
                session,
                tag
        );
    }

    private AgentCallbackContext buildToolContext(
            AgentCallbackContext ctx,
            ToolCall singleToolCall,
            Session session,
            Map<String, Object> extra
    ) {
        AgentCallbackContext toolCtx = AgentCallbackContext.builder()
                .agent(ctx.getAgent())
                .inputs(ToolCallInputsWithMeta.withMetaBuilder()
                        .toolCall(singleToolCall)
                        .toolName(singleToolCall.getName())
                        .toolArgs(singleToolCall.getArguments())
                        .build())
                .config(ctx.getConfig())
                .session(session)
                .context(ctx.getContext())
                .extra(extra)
                .build();
        if (ctx.hasSteeringQueue()) {
            toolCtx.bindSteeringQueue(ctx.getSteeringQueue());
        }
        return toolCtx;
    }

    private ToolExecutionEntry runSingleToolCall(
            AgentCallbackContext parentCtx,
            AgentCallbackContext toolCtx,
            ToolCall singleToolCall,
            Session session,
            String tag
    ) {
        return ExceptionBoundary.recover("tool.execute", t -> handleToolFailure(parentCtx, toolCtx, singleToolCall, t),
                () -> {
                    ToolExecutionEntry result;
                    try {
                        result = railedExecuteSingleToolCall(toolCtx, singleToolCall, session, tag);
                    } finally {
                        toolCtx.getExtra().remove("_skip_tool");
                    }
                    mergeExtra(toolCtx, parentCtx);
                    propagateForceFinish(toolCtx, parentCtx);

                    if (toolCtx.getInputs() instanceof ToolCallInputs inputs) {
                        Object toolResult = inputs.getToolResult() != null
                                ? inputs.getToolResult()
                                : (result != null ? result.result() : null);
                        ToolMessage toolMsg = inputs.getToolMsg() != null
                                ? inputs.getToolMsg()
                                : (result != null ? result.toolMessage() : null);
                        if (Boolean.TRUE.equals(toolCtx.getExtra().get(McpAsyncTaskContracts.SUPPRESS_TOOL_RESULT))) {
                            return new ToolExecutionEntry(toolResult, null);
                        }
                        return new ToolExecutionEntry(toolResult, toolMsg);
                    }
                    return result;
                });
    }

    /** 工具执行失败：先回写 extra/force-finish，再还原中断或构造错误 ToolMessage。 */
    private ToolExecutionEntry handleToolFailure(AgentCallbackContext parentCtx, AgentCallbackContext toolCtx,
            ToolCall singleToolCall, Throwable e) {
        mergeExtra(toolCtx, parentCtx);
        propagateForceFinish(toolCtx, parentCtx);
        ToolInterruptException interruptException = unwrapToolInterrupt(e);
        if (interruptException != null) {
            Loggers.AGENT.debug("Ability execution interrupted for tool {}: {}",
                    singleToolCall.getName(), interruptException.getMessage());
            return new ToolExecutionEntry(interruptException, null);
        }

        String errorMsg = "Ability execution error: "
                + (e instanceof BaseError be ? be.toString() : e.getMessage());
        Loggers.AGENT.error(errorMsg);

        Object toolResult = null;
        ToolMessage toolMessage = null;
        if (toolCtx.getInputs() instanceof ToolCallInputs inputs) {
            toolResult = inputs.getToolResult();
            toolMessage = inputs.getToolMsg();
        }
        if (toolMessage == null && e instanceof AbilityExecutionError aee) {
            toolMessage = aee.getToolMessage();
        }
        if (toolMessage == null) {
            toolMessage = ToolMessage.builder()
                    .content(errorMsg)
                    .toolCallId(singleToolCall.getId())
                    .build();
        }
        return new ToolExecutionEntry(toolResult, toolMessage);
    }

    private static void propagateForceFinish(AgentCallbackContext from, AgentCallbackContext to) {
        if (from == null || to == null || !from.hasForceFinishRequest()) {
            return;
        }
        to.requestForceFinish(from.consumeForceFinish().getResult());
    }

    private static void mergeExtra(AgentCallbackContext from, AgentCallbackContext to) {
        if (from == null || to == null || from.getExtra() == null || from.getExtra().isEmpty()) {
            return;
        }
        Map<String, Object> parentExtra = to.getExtra();
        if (parentExtra == null) {
            to.setExtra(copyExtra(from.getExtra()));
            return;
        }
        parentExtra.putAll(from.getExtra());
    }

    private static Map<String, Object> copyExtra(Map<String, Object> extra) {
        if (extra == null || extra.isEmpty()) {
            return new LinkedHashMap<>();
        }
        return new LinkedHashMap<>(extra);
    }

    private static void shutdownParallelExecutor(ExecutorService executor) {
        executor.shutdown();
        try {
            if (!executor.awaitTermination(60, TimeUnit.SECONDS)) {
                executor.shutdownNow();
            }
        } catch (InterruptedException e) {
            executor.shutdownNow();
        }
    }

    private static List<ToolCall> normalizeToolCalls(Object toolCall) {
        List<ToolCall> result = new ArrayList<>();
        if (toolCall instanceof List<?> list) {
            for (Object item : list) {
                if (item instanceof ToolCall tc) {
                    result.add(tc);
                }
            }
        } else if (toolCall instanceof ToolCall tc) {
            result.add(tc);
        } else {
            Loggers.AGENT.warning("execute ability input tool call is invalid: " +
                    (toolCall != null ? toolCall.getClass().getName() : "null"));
        }
        return result;
    }

    private static ToolInterruptException unwrapToolInterrupt(Throwable throwable) {
        Throwable current = throwable;
        while (current != null) {
            if (current instanceof ToolInterruptException interruptException) {
                return interruptException;
            }
            current = current.getCause();
        }
        throw new IllegalStateException("unwrapToolInterrupt() returned no value");
    }

    private ToolExecutionEntry railedExecuteSingleToolCall(
            AgentCallbackContext ctx,
            ToolCall toolCall,
            Session session,
            String tag
    ) {
        return RailExecutor.execute(
                ctx,
                AgentCallbackEvent.BEFORE_TOOL_CALL,
                AgentCallbackEvent.AFTER_TOOL_CALL,
                AgentCallbackEvent.ON_TOOL_EXCEPTION,
                () -> {
                    if (Boolean.TRUE.equals(ctx.getExtra().get("_skip_tool"))) {
                        if (ctx.getInputs() instanceof ToolCallInputs inputs) {
                            return new ToolExecutionEntry(inputs.getToolResult(), inputs.getToolMsg());
                        }
                        return new ToolExecutionEntry(null, null);
                    }

                    if (ctx.getInputs() instanceof ToolCallInputs inputs) {
                        if (inputs.getToolName() != null && !inputs.getToolName().isEmpty()) {
                            toolCall.setName(inputs.getToolName());
                        }
                        if (inputs.getToolArgs() != null) {
                            toolCall.setArguments(
                                    inputs.getToolArgs() instanceof String s
                                            ? s
                                            : MAPPER.writeValueAsString(inputs.getToolArgs())
                            );
                        }
                    }

                    ToolExecutionEntry result = executeSingleToolCallWithA2a(ctx, toolCall, session, tag);

                    if (ctx.getInputs() instanceof ToolCallInputs inputs) {
                        inputs.setToolCall(toolCall);
                        inputs.setToolName(toolCall.getName());
                        inputs.setToolArgs(toolCall.getArguments());
                        inputs.setToolResult(result.result());
                        inputs.setToolMsg(result.toolMessage());
                    }
                    return result;
                }
        ).orElseGet(() -> new ToolExecutionEntry(null, null));
    }

    /**
     * A2A streaming branch: when the ability is a remote {@link AgentCard} with
     * streaming enabled, drive {@code invokeStreaming} so mid-flight frames reach
     * the SA tool column ({@link com.openjiuwen.jni.JniRemoteToolColumn}) and progress speak, instead
     * of waiting on a blocking non-streaming invoke.
     */
    private ToolExecutionEntry executeSingleToolCallWithA2a(
            AgentCallbackContext ctx,
            ToolCall toolCall,
            Session session,
            String tag
    ) {
        String toolName = toolCall.getName();
        Object ability = get(toolName);
        if (!(ability instanceof AgentCard agentCard)) {
            return executeSingleToolCall(toolCall, session, tag, ctx);
        }
        String agentId = agentCard.getId() != null ? agentCard.getId() : agentCard.getName();
        Object agentInstance = Runner.resourceMgr().getAgent(agentId);
        if (!(agentInstance instanceof com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent remoteAgent)
                || !remoteAgent.isStreamingEnabled()) {
            return executeSingleToolCall(toolCall, session, tag, ctx);
        }
        return ExceptionBoundary.recover("a2a.invokeStreaming", t -> {
            String detail = t instanceof BaseError be
                    ? be.toString()
                    : (t.getMessage() != null ? t.getMessage() : t.getClass().getSimpleName());
            String errorMsg = "Agent execution error: " + detail;
            Loggers.AGENT.error(errorMsg, t);
            throw buildRemoteExecutionError(toolCall, errorMsg);
        }, () -> {
            Map<String, Object> toolArgs = parseToolArgs(toolCall.getArguments());
            if (session != null) {
                toolArgs.putIfAbsent(
                        "conversation_id",
                        session.getSessionId() + ":" + toolCall.getId());
            }
            Object result = remoteAgent.invokeStreaming(
                    toolArgs,
                    event -> {
                        // Mid-flight remote-delegation progress U* reaches rust
                        // core `remote_a2a_progress_speak_bridge` (parse /
                        // stale-terminal tracking / async sink publish; speak +
                        // context commit degrade to the None branches — the
                        // Java-side ctx/engine are not crossable here). Tool
                        // column deltas are owned by rust core
                        // `remote_a2a_stream_bridge` / `JniRemoteToolColumn`.
                        try {
                            com.openjiuwen.jni.JniDuplexReActAgent.forwardRemoteProgress(
                                    agentId,
                                    toolCall.getName(),
                                    MAPPER.writeValueAsString(event));
                        } catch (JsonProcessingException ignored) {
                            // progress forwarding is best-effort
                        }
                    });
            if (result instanceof Map<?, ?> map) {
                @SuppressWarnings("unchecked")
                Map<String, Object> resultMap = (Map<String, Object>) map;
                com.openjiuwen.jni.JniRemoteToolColumn.flushFinalOutput(resultMap, toolCall.getName());
            }
            String content = formatToolResultContent(result);
            ToolMessage toolMessage = ToolMessage.builder()
                    .content(content)
                    .toolCallId(toolCall.getId())
                    .build();
            return new ToolExecutionEntry(result, toolMessage);
        });
    }

    @Override
    public ToolExecutionEntry executeSingleToolCall(ToolCall toolCall, Session session, String tag) {
        return executeSingleToolCall(toolCall, session, tag, null);
    }

    public ToolExecutionEntry executeSingleToolCall(
            ToolCall toolCall,
            Session session,
            String tag,
            AgentCallbackContext ctx
    ) {
        JniDuplexReActAgent sink = this.jniAgent;
        if (sink != null && toolCall != null) {
            List<ToolExecutionEntry> viaRust =
                    tryExecuteViaRust(sink, toolCall, session, tag);
            if (viaRust != null && !viaRust.isEmpty()) {
                return viaRust.get(0);
            }
        }
        String toolName = toolCall.getName();
        Map<String, Object> toolArgs = parseToolArgs(toolCall.getArguments());
        Map<String, Object> invokeKwargs = assembleToolKwargs(session, ctx);

        Object ability = get(toolName);
        if (ability instanceof ToolCard && !(ability instanceof WorkflowCard) && !(ability instanceof AgentCard)) {
            return invokeRegisteredTool(
                    new Invocation(toolCall, session, ctx, toolArgs, invokeKwargs), tag, (ToolCard) ability);
        }
        if (ability instanceof WorkflowCard || ability instanceof AgentCard) {
            return super.executeSingleToolCall(toolCall, session, tag);
        }
        // ANDROID_PROFILE_BEGIN:mcp
        if (ability instanceof McpServerConfig) {
            throw buildRemoteExecutionError(toolCall,
                    "MCP server name is not directly executable: " + toolName);
        }

        Tool mcpTool = resolveMcpToolByName(toolName, tag);
        if (mcpTool != null) {
            return invokeResolvedTool(
                        new Invocation(toolCall, session, ctx, toolArgs, invokeKwargs), mcpTool);
        }
        // ANDROID_PROFILE_END

        Tool fallback = getToolFromResourceMgr(toolName, tag);
        if (fallback != null) {
            return invokeResolvedTool(
                        new Invocation(toolCall, session, ctx, toolArgs, invokeKwargs), fallback);
        }

        return super.executeSingleToolCall(toolCall, session, tag);
    }

    /** 一次工具调用的公共入参，避免层层传递超长参数表。 */
    private record Invocation(ToolCall toolCall, Session session, AgentCallbackContext ctx,
            Map<String, Object> toolArgs, Map<String, Object> invokeKwargs) {
    }

    private ToolExecutionEntry invokeRegisteredTool(Invocation inv, String tag, ToolCard toolCard) {
        String toolId = toolCard.getId() != null ? toolCard.getId() : toolCard.getName();
        Tool tool = getToolFromResourceMgr(toolId, tag);
        if (tool == null) {
            throw buildRemoteExecutionError(inv.toolCall(), "Tool instance not found in resource_mgr: " + toolId);
        }
        return invokeResolvedTool(inv, tool);
    }

    private ToolExecutionEntry invokeResolvedTool(Invocation inv, Tool tool) {
        Tool executable = resolveDuplexMcpTool(tool);
        Object result = ExceptionBoundary.recover("tool.invoke", t -> {
            String errorMsg = "Tool execution error: "
                    + (t instanceof BaseError be ? be.toString() : t.getMessage());
            Loggers.AGENT.error(errorMsg);
            throw buildRemoteExecutionError(inv.toolCall(), errorMsg);
        }, () -> invokeToolDirect(executable, inv.toolArgs(), inv.session(), inv.invokeKwargs()));

        Map<String, Object> responseMeta = drainResponseMetaSink(inv.invokeKwargs());
        AgentCallbackContext ctx = inv.ctx();
        if (ctx != null && ctx.getInputs() instanceof ToolCallInputsWithMeta inputs && !responseMeta.isEmpty()) {
            inputs.setToolResponseMeta(responseMeta);
        }
        String content = formatToolResultContent(unwrapToolResult(result));
        ToolMessage toolMessage = ToolMessage.builder()
                .content(content)
                .toolCallId(inv.toolCall().getId())
                .build();
        return new ToolExecutionEntry(result, toolMessage);
    }

    private Map<String, Object> assembleToolKwargs(Session session, AgentCallbackContext ctx) {
        Map<String, Object> kwargs = new LinkedHashMap<>();
        if (session != null) {
            kwargs.put("session", session);
        }
        if (ctx != null) {
            kwargs.put(McpAsyncTaskContracts.RESPONSE_META_SINK_KWARG, new LinkedHashMap<>());
            if (ctx.getInputs() instanceof ToolCallInputsWithMeta inputs
                    && inputs.getToolRequestMeta() != null
                    && !inputs.getToolRequestMeta().isEmpty()) {
                kwargs.put(McpAsyncTaskContracts.REQUEST_META_KWARG, inputs.getToolRequestMeta());
            }
            if (ctx.getAgent() instanceof DuplexReActAgent duplexAgent) {
                // Prefer host agent.stream (rust JNI) for MCP LLM rounds so we do not
                // force ensureJavaOrchestrationReady via getController().
                kwargs.put(
                        McpAsyncTaskContracts.MCP_ASYNC_TASK_HOST_AGENT_KWARG,
                        duplexAgent);
                kwargs.put(
                        McpAsyncTaskContracts.MCP_ASYNC_TASK_DUPLEX_API_KWARG,
                        duplexAgent.getController());
                // NOT `instanceof Controller c`: getController() returns
                // DuplexController extends Controller, so that is an
                // unconditional pattern — legal from Java 21 only. The android
                // profile compiles with --release 17; the null check is the whole
                // semantics (an unconditional pattern does not match null).
                Controller controller = duplexAgent.getController();
                if (controller != null) {
                    kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_CONTROLLER_KWARG, controller);
                }
            } else if (ctx.getAgent() instanceof com.openjiuwen.core.singleagent.BaseAgent baseAgent) {
                kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_HOST_AGENT_KWARG, baseAgent);
            }
            if (mcpAsyncTaskResultSink != null) {
                kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_SINK_KWARG, mcpAsyncTaskResultSink);
            }
        else {
            // 其余情况不处理
        }
    }
        return kwargs;
    }

    /**
     * Thin-shell: Java {@code AsyncMcpTool} wrap removed; rust owns mcp.task.
     * Identity-passthrough for leftover java-legacy ability paths.
     */
    Tool resolveDuplexMcpTool(Tool tool) {
        return tool;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> drainResponseMetaSink(Map<String, Object> kwargs) {
        if (kwargs == null) {
            return Map.of();
        }
        Object sink = kwargs.get(McpAsyncTaskContracts.RESPONSE_META_SINK_KWARG);
        if (!(sink instanceof Map<?, ?> sinkMap) || sinkMap.isEmpty()) {
            return Map.of();
        }
        Map<String, Object> copy = new LinkedHashMap<>();
        sinkMap.forEach((key, value) -> copy.put(String.valueOf(key), value));
        return Map.copyOf(copy);
    }

    /** 经统一异常边界执行 {@code Tool#invoke}（该接口沿用 {@code throws Exception} 签名）。 */
    private static Object invokeToolDirect(
            Tool tool,
            Map<String, Object> toolArgs,
            Session session,
            Map<String, Object> kwargs
    ) {
        if (session != null) {
            SessionContextHolder.setCurrentSession(session);
        }
        try {
            return ExceptionBoundary.call("tool.invoke", () -> tool.invoke(toolArgs, kwargs));
        } finally {
            SessionContextHolder.clearCurrentSession();
        }
    }

    // ANDROID_PROFILE_BEGIN:mcp
    private Tool resolveMcpToolByName(String toolName, String tag) {
        for (Object ability : list()) {
            if (!(ability instanceof McpServerConfig mcpServer)) {
                continue;
            }
            java.util.Optional<Tool> resolved = ExceptionBoundary.recover("resourceMgr.getMcpTool", t -> {
                Loggers.AGENT.debug("Failed to resolve MCP tool {} from server {}: {}",
                        toolName, mcpServer.getServerName(), t.getMessage());
                return java.util.Optional.empty();
            }, () -> {
                String toolId = com.openjiuwen.core.runner.resourcemanager.ToolMgr.generateMcpToolId(
                        mcpServer.getServerId(),
                        mcpServer.getServerName(),
                        toolName
                );
                Tool directTool = getToolFromResourceMgr(toolId, tag);
                if (directTool != null && directTool.getCard() != null) {
                    return java.util.Optional.of(directTool);
                }
                for (Tool tool : mcpToolsFrom(toolName, mcpServer)) {
                    return java.util.Optional.of(tool);
                }
                return java.util.Optional.empty();
            });
            if (resolved.isPresent()) {
                return resolved.get();
            }
        }
        throw new IllegalStateException("resolveMcpToolByName() returned no value");
    }
    /** 从指定 MCP server 取回可用 Tool 列表（只保留有 card 的）。 */
    private List<Tool> mcpToolsFrom(String toolName, McpServerConfig mcpServer) {
        Object toolsObj = Runner.resourceMgr().getMcpTool(new com.openjiuwen.core.runner.resourcemanager.ResourceMgr.McpToolQuery(
                List.of(toolName),
                null,
                mcpServer.getServerName(),
                null,
                TagMatchStrategy.ALL,
                true
        ));
        if (!(toolsObj instanceof List<?> toolList)) {
            return List.of();
        }
        List<Tool> resolved = new ArrayList<>();
        for (Object toolObj : toolList) {
            if (toolObj instanceof Tool tool && tool.getCard() != null) {
                resolved.add(tool);
            }
        }
        return resolved;
    }

    // ANDROID_PROFILE_END

    private static Tool getToolFromResourceMgr(String toolId, String tag) {
        Object toolObj = tag != null && !tag.isBlank()
                ? Runner.resourceMgr().getTool(toolId, tag, TagMatchStrategy.ALL)
                : Runner.resourceMgr().getTool(toolId);
        if (!(toolObj instanceof Tool tool)) {
            throw new IllegalStateException("getToolFromResourceMgr() returned no value");
        }
        return tool;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseToolArgs(String rawArgs) {
        return parseToolArgsToMutableMap(rawArgs);
    }

    /**
     * Parses tool arguments, unwrapping double-encoded JSON strings that some models emit
     * (arguments = "\"{...}\"") so local tools receive a real key/value map.
     */
    @SuppressWarnings("unchecked")
    static Map<String, Object> parseToolArgsToMutableMap(String rawArgs) {
        Object parsed = unwrapToolArgsJson(rawArgs);
        if (parsed instanceof Map<?, ?> map) {
            Map<String, Object> result = new LinkedHashMap<>();
            map.forEach((key, value) -> result.put(String.valueOf(key), value));
            return result;
        }
        return new LinkedHashMap<>();
    }

    /**
     * Canonical JSON-object string for history / provider replay.
     * Models sometimes emit {@code arguments} as a JSON string wrapping another JSON object
     * ({@code "\"{...}\""}); DashScope rejects that shape with HTTP 400 on the next turn.
     */
    public static String normalizeToolCallArgumentsJson(String rawArgs) {
        if (rawArgs == null || rawArgs.isBlank()) {
            return "{}";
        }
        Object parsed = unwrapToolArgsJson(rawArgs);
        if (parsed instanceof Map<?, ?> map) {
            try {
                Map<String, Object> result = new LinkedHashMap<>();
                map.forEach((key, value) -> result.put(String.valueOf(key), value));
                return MAPPER.writeValueAsString(result);
            } catch (JsonProcessingException ignored) {
                return rawArgs;
            }
        }
        return rawArgs;
    }

    /**
     * Copy tool calls with {@link #normalizeToolCallArgumentsJson} applied to each arguments field.
     */
    public static List<ToolCall> normalizeToolCallsForHistory(List<ToolCall> toolCalls) {
        if (toolCalls == null || toolCalls.isEmpty()) {
            return toolCalls;
        }
        List<ToolCall> normalized = new ArrayList<>(toolCalls.size());
        for (ToolCall toolCall : toolCalls) {
            if (toolCall == null) {
                continue;
            }
            String args = normalizeToolCallArgumentsJson(toolCall.getArguments());
            if (args.equals(toolCall.getArguments() == null ? "" : toolCall.getArguments())) {
                normalized.add(toolCall);
                continue;
            }
            normalized.add(ToolCall.builder()
                    .id(toolCall.getId())
                    .type(toolCall.getType())
                    .name(toolCall.getName())
                    .arguments(args)
                    .index(toolCall.getIndex())
                    .build());
        }
        return normalized;
    }

    private static Object unwrapToolArgsJson(String rawArgs) {
        if (rawArgs == null || rawArgs.isBlank()) {
            throw new IllegalStateException("unwrapToolArgsJson() returned no value");
        }
        try {
            Object parsed = MAPPER.readValue(rawArgs, Object.class);
            int guard = 0;
            while (parsed instanceof String text && guard++ < 3) {
                String trimmed = text.trim();
                if (trimmed.isEmpty()
                        || !(trimmed.startsWith("{")
                                || trimmed.startsWith("[")
                                || trimmed.startsWith("\""))) {
                    break;
                }
                parsed = MAPPER.readValue(trimmed, Object.class);
            }
            return parsed;
        } catch (JsonProcessingException ignored) {
            throw new IllegalStateException("unwrapToolArgsJson() returned no value");
        }
    }

    /**
     * Prefer nested output/response/result when present (remote/MCP wrappers).
     */
    static Object unwrapToolResult(Object result) {
        if (!(result instanceof Map<?, ?> resultMap)) {
            return result;
        }
        Object output = resultMap.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            return output;
        }
        Object response = resultMap.get("response");
        if (response != null && !String.valueOf(response).isBlank()) {
            return response;
        }
        Object inner = resultMap.get("result");
        if (inner != null) {
            return inner;
        }
        return result;
    }

    /**
     * Persist tool results as JSON (not {@link String#valueOf} / Map#toString).
     * Java Map literals in history are invalid JSON and cause provider HTTP 400 on the next turn.
     */
    static String formatToolResultContent(Object result) {
        if (result == null) {
            return "null";
        }
        if (result instanceof String text) {
            return text;
        }
        if (result instanceof Map<?, ?>
                || result instanceof List<?>
                || result instanceof Number
                || result instanceof Boolean) {
            try {
                return MAPPER.writeValueAsString(result);
            } catch (JsonProcessingException ignored) {
                return String.valueOf(result);
            }
        }
        return String.valueOf(result);
    }

    static String buildToolMessageContent(Object result) {
        return formatToolResultContent(unwrapToolResult(result));
    }

    private static AbilityExecutionError buildRemoteExecutionError(ToolCall toolCall, String message) {
        return new AbilityExecutionError(
                StatusCode.AGENT_TOOL_EXECUTION_ERROR,
                message,
                ToolMessage.builder()
                        .content(message)
                        .toolCallId(toolCall.getId())
                        .build());
    }

    // --- rust execute bridge (was BridgingDuplexAbilityManager) ---

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private volatile JniDuplexReActAgent jniAgent;

    public void setJniAgentSink(JniDuplexReActAgent jniAgent) {
        this.jniAgent = jniAgent;
    }

    private List<AbilityManager.ToolExecutionEntry> tryExecuteViaRust(
            JniDuplexReActAgent sink,
            Object toolCall,
            Session session,
            String tag) {
        return ExceptionBoundary.recover("duplex.executeTools", t -> {
            if (t instanceof BaseError be) {
                throw be;
            }
            if (!DuplexReActAgent.isJavaLegacyFallbackEnabled(true)) {
                throw ErrorHelper.buildError(
                        StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg",
                        "rust executeTools failed: " + t.getMessage());
            }
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=ability_execute "
                            + "reason=executeTools_exception:{} tag={}",
                    t.getMessage(), tag);
            return new ArrayList<>();
        }, () -> {
            List<AbilityManager.ToolExecutionEntry> viaRust =
                    executeViaRust(sink, toolCall, session, tag);
            if (viaRust != null) {
                return viaRust;
            }
            if (!DuplexReActAgent.isJavaLegacyFallbackEnabled(true)) {
                throw ErrorHelper.buildError(
                        StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg",
                        "rust executeTools failed; java-legacy ability execute disabled. "
                                + "Set -Dopenjiuwen.duplex.java_legacy=true to allow.");
            }
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=ability_execute "
                            + "reason=executeTools_failed_or_unparseable tag={}",
                    tag);
            return new ArrayList<>();
        });
    }

    private static List<AbilityManager.ToolExecutionEntry> executeViaRust(
            JniDuplexReActAgent sink,
            Object toolCall,
            Session session,
            String tag) {
        List<ToolCall> toolCalls = collectToolCalls(toolCall);
        if (toolCalls.isEmpty()) {
            return List.of();
        }
        Map<String, Object> request = new LinkedHashMap<>();
        request.put("tool_calls", toolCalls);
        if (session != null && session.getSessionId() != null) {
            request.put("session_id", session.getSessionId());
        }
        if (tag != null) {
            request.put("tag", tag);
        }
        Loggers.AGENT.info(
                "[duplex-runtime] runtime=rust op=ability_execute_tools tool_calls={} tag={}",
                toolCalls.size(), tag);
        String resultJson = sink.executeTools(GSON.toJson(request));
        return hydrateToolExecutionEntries(resultJson);
    }

    private static List<ToolCall> collectToolCalls(Object toolCall) {
        List<ToolCall> result = new ArrayList<>();
        if (toolCall instanceof List<?> list) {
            for (Object item : list) {
                if (item instanceof ToolCall tc) {
                    result.add(tc);
                }
            }
        } else if (toolCall instanceof ToolCall tc) {
            result.add(tc);
        }
        else {
            // 其余情况不处理
        }
        return result;
    }

    /**
     * Parse rust {@code executeTools} JSON array into Java entries.
     * Returns {@code null} when the payload is an error envelope or unusable.
     */
    public static List<AbilityManager.ToolExecutionEntry> hydrateToolExecutionEntries(String resultJson) {
        if (resultJson == null || resultJson.isBlank()) {
            return new ArrayList<>();
        }
        JsonElement root;
        try {
            root = JsonParser.parseString(resultJson);
        } catch (com.google.gson.JsonSyntaxException e) {
            return new ArrayList<>();
        }
        if (root.isJsonObject()) {
            JsonObject obj = root.getAsJsonObject();
            if (obj.has("result_type")
                    && "error".equals(String.valueOf(obj.get("result_type").getAsString()))) {
                return new ArrayList<>();
            }
            if (obj.has("code") && obj.has("message")) {
                return new ArrayList<>();
            }
        }
        if (!root.isJsonArray()) {
            throw new IllegalStateException("hydrateToolExecutionEntries() expects a JSON array but got: "
                    + resultJson);
        }
        JsonArray arr = root.getAsJsonArray();
        return hydrateEntries(root.getAsJsonArray());
    }

    /** 把 rust 的 executeTools JSON 数组还原成执行记录。 */
    private static List<AbilityManager.ToolExecutionEntry> hydrateEntries(JsonArray arr) {
        List<AbilityManager.ToolExecutionEntry> entries = new ArrayList<>(arr.size());
        for (JsonElement el : arr) {
            if (!el.isJsonObject()) {
                continue;
            }
            JsonObject entry = el.getAsJsonObject();
            ToolMessage toolMessage = parseToolMessage(entry).orElse(null);
            Object result = entry.has("result") && !entry.get("result").isJsonNull()
                    ? GSON.fromJson(entry.get("result"), Object.class)
                    : null;
            entries.add(new AbilityManager.ToolExecutionEntry(result, toolMessage));
        }
        return entries;
    }

    /** 解析 entry.tool_message；该字段缺失或不是对象时返回 empty。 */
    private static java.util.Optional<ToolMessage> parseToolMessage(JsonObject entry) {
        if (!entry.has("tool_message") || !entry.get("tool_message").isJsonObject()) {
            return java.util.Optional.empty();
        }
        JsonObject tmObj = entry.getAsJsonObject("tool_message");
        ToolMessage toolMessage = new ToolMessage();
        toolMessage.setRole(tmObj.has("role") && !tmObj.get("role").isJsonNull()
                ? tmObj.get("role").getAsString() : "tool");
        if (tmObj.has("content") && !tmObj.get("content").isJsonNull()) {
            toolMessage.setContent(GSON.fromJson(tmObj.get("content"), Object.class));
        }
        String toolCallId = null;
        if (tmObj.has("tool_call_id") && !tmObj.get("tool_call_id").isJsonNull()) {
            toolCallId = tmObj.get("tool_call_id").getAsString();
        } else if (tmObj.has("toolCallId") && !tmObj.get("toolCallId").isJsonNull()) {
            toolCallId = tmObj.get("toolCallId").getAsString();
        }
        if (toolCallId != null) {
            toolMessage.setToolCallId(toolCallId);
        }
        if (tmObj.has("name") && !tmObj.get("name").isJsonNull()) {
            toolMessage.setName(tmObj.get("name").getAsString());
        }
        return java.util.Optional.of(toolMessage);
    }

    @Override
    public AbilityManager.AddAbilityResult add(Object ability) {
        AbilityManager.AddAbilityResult result = super.add(ability);
        JniDuplexReActAgent sink = this.jniAgent;
        if (sink == null) {
            return result;
        }
        if (ability instanceof ToolCard tc) {
            forwardCard(sink, tc);
        } else if (ability instanceof com.openjiuwen.core.singleagent.schema.AgentCard agentCard) {
            // Schema for rust LLM tool list (execute still uses resourceMgr LocalFunction).
            forwardAgentCard(sink, agentCard);
        }
        // ANDROID_PROFILE_BEGIN:mcp
        else if (ability instanceof McpServerConfig mcpConfig) {
            forwardMcpServerCards(sink, mcpConfig);
        }
        // ANDROID_PROFILE_END
        else if (ability instanceof List<?> list) {
            for (Object item : list) {
                if (item instanceof ToolCard tc) {
                    forwardCard(sink, tc);
                } else if (item instanceof com.openjiuwen.core.singleagent.schema.AgentCard agentCard) {
                    forwardAgentCard(sink, agentCard);
                }
            else {
                // 其余情况不处理
            }
        }
        }
        else {
            // 其余情况不处理
        }
        return result;
    }

    private void forwardAgentCard(
            JniDuplexReActAgent sink,
            com.openjiuwen.core.singleagent.schema.AgentCard agentCard) {
        String agentId = agentCard.getId() != null && !agentCard.getId().isBlank()
                ? agentCard.getId()
                : agentCard.getName();
        String name = agentCard.getName() != null && !agentCard.getName().isBlank()
                ? agentCard.getName()
                : agentId;
        // Match AbilityManager.sinkAgentAbilityToRust card id so rust
        // Ability::Tool dispatch resolves the LocalFunction in resourceMgr.
        forwardCard(
                sink,
                ToolCard.builder()
                        .id("agent_ability_" + agentId)
                        .name(name)
                        .description(agentCard.getDescription() != null ? agentCard.getDescription() : "")
                        .inputParams(agentCard.getInputParamsAsMap())
                        .build());
    }

    // ANDROID_PROFILE_BEGIN:mcp
    private void forwardMcpServerCards(JniDuplexReActAgent sink, McpServerConfig mcpConfig) {
        ExceptionBoundary.recoverRun("addTool(rust schema bridge)", t ->
                Loggers.AGENT.warning("addTool (rust schema bridge, MCP expansion) failed for server "
                        + mcpConfig.getServerName() + ": " + t),
                () -> {
                    Object mcpTools = Runner.resourceMgr().getMcpTool(new com.openjiuwen.core.runner.resourcemanager.ResourceMgr.McpToolQuery(
                            null,
                            mcpConfig.getServerId(),
                            mcpConfig.getServerName(),
                            null,
                            TagMatchStrategy.ALL,
                            true
                    ));
                    if (mcpTools instanceof List<?> toolList) {
                        for (Object toolObj : toolList) {
                            if (toolObj instanceof Tool tool && tool.getCard() != null) {
                                forwardCard(sink, tool.getCard());
                            }
                        }
                    } else if (mcpTools instanceof Tool tool && tool.getCard() != null) {
                        forwardCard(sink, tool.getCard());
                    }
                });
    }
    // ANDROID_PROFILE_END

    private void forwardCard(JniDuplexReActAgent sink, ToolCard tc) {
        ExceptionBoundary.recoverRun("addTool(rust schema bridge)", t ->
                Loggers.AGENT.warning("addTool (rust schema bridge) failed for tool "
                        + tc.getName() + ": " + t),
                () -> {
                    String cardJson = GSON.toJson(Map.of(
                            "id", tc.getId() != null ? tc.getId() : "",
                            "name", tc.getName() != null ? tc.getName() : "",
                            "description", tc.getDescription() != null ? tc.getDescription() : "",
                            "input_params", tc.getInputParams() != null ? tc.getInputParams() : Map.of()
                    ));
                    sink.addTool(cardJson);
                });
    }
}
