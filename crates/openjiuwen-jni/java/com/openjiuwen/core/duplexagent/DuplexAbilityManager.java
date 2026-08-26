/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.singleagent.interrupt.ToolInterruptException;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.RailExecutor;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.singleagent.rail.ToolCallInputsWithMeta;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.foundation.tool.mcp.client.McpTaskClientRegistrar;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.McpTool;
import com.openjiuwen.core.session.SessionContextHolder;
import com.openjiuwen.core.workflow.WorkflowCard;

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
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSinkSource;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskPromptConfig;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
/**
 * Duplex {@link AbilityManager} with optional parallel tool execution per batch.
 */
public class DuplexAbilityManager extends AbilityManager implements McpAsyncTaskResultSinkSource {

    static {
        McpTaskClientRegistrar.ensureRegistered();
    }

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private boolean parallelToolExecutionEnabled;
    private McpAsyncTaskResultSink mcpAsyncTaskResultSink;
    private McpAsyncTaskPromptConfig mcpAsyncTaskPromptConfig = McpAsyncTaskPromptConfig.DEFAULT;

    public void setMcpAsyncTaskResultSink(McpAsyncTaskResultSink sink) {
        this.mcpAsyncTaskResultSink = sink;
    }

    public McpAsyncTaskResultSink getMcpAsyncTaskResultSink() {
        return mcpAsyncTaskResultSink;
    }

    public void setMcpAsyncTaskPromptConfig(McpAsyncTaskPromptConfig promptConfig) {
        this.mcpAsyncTaskPromptConfig = promptConfig != null ? promptConfig : McpAsyncTaskPromptConfig.DEFAULT;
    }

    /**
     * Convenience for apps that only customize the DA MCP resume hint template.
     * Prefer this over constructing {@link McpAsyncTaskPromptConfig} directly.
     */
    public void setDelegateResumeHintTemplate(String template) {
        McpAsyncTaskPromptConfig base = mcpAsyncTaskPromptConfig != null
                ? mcpAsyncTaskPromptConfig
                : McpAsyncTaskPromptConfig.DEFAULT;
        setMcpAsyncTaskPromptConfig(base.setDelegateResumeHintTemplate(template));
    }

    public McpAsyncTaskPromptConfig getMcpAsyncTaskPromptConfig() {
        return mcpAsyncTaskPromptConfig;
    }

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
        List<ToolCall> toolCalls = normalizeToolCalls(toolCall);
        if (toolCalls.isEmpty()) {
            return List.of();
        }

        if (parallelToolExecutionEnabled) {
            if (toolCalls.size() == 1) {
                return List.of(executeOneToolCall(ctx, toolCalls.get(0), session, tag));
            }

            List<ToolExecutionEntry> finalResults = new ArrayList<>(
                    Collections.nCopies(toolCalls.size(), null));
            ExecutorService executor = Executors.newCachedThreadPool(r -> {
                Thread thread = new Thread(r, "duplex-parallel-tool-exec");
                thread.setDaemon(true);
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
                Thread.currentThread().interrupt();
                throw new RuntimeException("Parallel tool execution interrupted", interrupted);
            } catch (ExecutionException e) {
                Throwable cause = e.getCause() != null ? e.getCause() : e;
                if (cause instanceof RuntimeException runtimeException) {
                    throw runtimeException;
                }
                if (cause instanceof Exception exception) {
                    throw new RuntimeException("Parallel tool execution failed", exception);
                }
                throw new RuntimeException("Parallel tool execution failed", cause);
            } finally {
                shutdownParallelExecutor(executor);
            }
            return finalResults;
        }

        List<ToolExecutionEntry> finalResults = new ArrayList<>();
        for (ToolCall singleToolCall : toolCalls) {
            finalResults.add(executeOneToolCallSequential(ctx, singleToolCall, session, tag));
        }
        return finalResults;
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
        try {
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
                if (Boolean.TRUE.equals(toolCtx.getExtra().get(InFlightDelegationKeys.SUPPRESS_TOOL_RESULT))) {
                    return new ToolExecutionEntry(toolResult, null);
                }
                return new ToolExecutionEntry(toolResult, toolMsg);
            }
            return result;
        } catch (Exception e) {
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
            Thread.currentThread().interrupt();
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
        return null;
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
     * the SA tool column ({@link RemoteA2aStreamBridge} / {@link JniRemoteToolColumn})
     * and progress speak, instead of waiting on a blocking non-streaming invoke.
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
        try {
            Map<String, Object> toolArgs = parseToolArgs(toolCall.getArguments());
            if (session != null) {
                toolArgs.putIfAbsent(
                        "conversation_id",
                        session.getSessionId() + ":" + toolCall.getId());
            }
            com.openjiuwen.core.duplexagent.stream.AgentStreamEventEmitter streamEmitter =
                    RemoteA2aStreamBridge.resolveEmitter(ctx);
            com.openjiuwen.core.duplexagent.base.RemoteToolStreamTracker streamTracker =
                    new com.openjiuwen.core.duplexagent.base.RemoteToolStreamTracker();
            Object result = remoteAgent.invokeStreaming(
                    toolArgs,
                    event -> {
                        RemoteA2aStreamBridge.forward(
                                event,
                                toolCall.getId(),
                                toolCall.getName(),
                                streamTracker,
                                streamEmitter);
                        // Mirror Java `RemoteA2aToolExecutor.execute`'s event
                        // callback: mid-flight remote-delegation progress U*
                        // reaches rust core `remote_a2a_progress_speak_bridge`
                        // (parse / stale-terminal tracking / async sink
                        // publish; speak + context commit degrade to the
                        // None branches — the Java-side ctx/emitter/engine
                        // are not crossable here).
                        try {
                            com.openjiuwen.jni.JniDuplexReActAgent.forwardRemoteProgress(
                                    agentId,
                                    toolCall.getName(),
                                    MAPPER.writeValueAsString(event));
                        } catch (Exception ignored) {
                            // progress forwarding is best-effort
                        }
                    });
            RemoteA2aStreamBridge.flushFinalOutput(
                    result,
                    toolCall.getId(),
                    toolCall.getName(),
                    streamTracker,
                    streamEmitter);
            if (result instanceof Map<?, ?> map) {
                @SuppressWarnings("unchecked")
                Map<String, Object> resultMap = (Map<String, Object>) map;
                JniRemoteToolColumn.flushFinalOutput(resultMap, toolCall.getName());
            }
            String content = formatToolResultContent(result);
            ToolMessage toolMessage = ToolMessage.builder()
                    .content(content)
                    .toolCallId(toolCall.getId())
                    .build();
            return new ToolExecutionEntry(result, toolMessage);
        } catch (Exception e) {
            String detail = e instanceof BaseError be
                    ? be.toString()
                    : (e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName());
            String errorMsg = "Agent execution error: " + detail;
            Loggers.AGENT.error(errorMsg, e);
            throw buildRemoteExecutionError(toolCall, errorMsg);
        }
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
        String toolName = toolCall.getName();
        Map<String, Object> toolArgs = parseToolArgs(toolCall.getArguments());
        Map<String, Object> invokeKwargs = assembleToolKwargs(session, ctx);

        Object ability = get(toolName);
        if (ability instanceof ToolCard && !(ability instanceof WorkflowCard) && !(ability instanceof AgentCard)) {
            return invokeRegisteredTool(toolCall, session, tag, ctx, toolArgs, invokeKwargs, (ToolCard) ability);
        }
        if (ability instanceof WorkflowCard || ability instanceof AgentCard) {
            return super.executeSingleToolCall(toolCall, session, tag);
        }
        if (ability instanceof McpServerConfig) {
            throw buildRemoteExecutionError(toolCall,
                    "MCP server name is not directly executable: " + toolName);
        }

        Tool mcpTool = resolveMcpToolByName(toolName, tag);
        if (mcpTool != null) {
            return invokeResolvedTool(toolCall, session, ctx, toolArgs, invokeKwargs, mcpTool);
        }

        Tool fallback = getToolFromResourceMgr(toolName, tag);
        if (fallback != null) {
            return invokeResolvedTool(toolCall, session, ctx, toolArgs, invokeKwargs, fallback);
        }

        return super.executeSingleToolCall(toolCall, session, tag);
    }

    private ToolExecutionEntry invokeRegisteredTool(
            ToolCall toolCall,
            Session session,
            String tag,
            AgentCallbackContext ctx,
            Map<String, Object> toolArgs,
            Map<String, Object> invokeKwargs,
            ToolCard toolCard
    ) {
        String toolId = toolCard.getId() != null ? toolCard.getId() : toolCard.getName();
        Tool tool = getToolFromResourceMgr(toolId, tag);
        if (tool == null) {
            throw buildRemoteExecutionError(toolCall, "Tool instance not found in resource_mgr: " + toolId);
        }
        return invokeResolvedTool(toolCall, session, ctx, toolArgs, invokeKwargs, tool);
    }

    private ToolExecutionEntry invokeResolvedTool(
            ToolCall toolCall,
            Session session,
            AgentCallbackContext ctx,
            Map<String, Object> toolArgs,
            Map<String, Object> invokeKwargs,
            Tool tool
    ) {
        Tool executable = resolveDuplexMcpTool(tool);
        Object result;
        try {
            result = invokeToolDirect(executable, toolArgs, session, invokeKwargs);
        } catch (Exception e) {
            String errorMsg = "Tool execution error: "
                    + (e instanceof BaseError be ? be.toString() : e.getMessage());
            Loggers.AGENT.error(errorMsg);
            throw buildRemoteExecutionError(toolCall, errorMsg);
        }

        Map<String, Object> responseMeta = drainResponseMetaSink(invokeKwargs);
        if (ctx != null && ctx.getInputs() instanceof ToolCallInputsWithMeta inputs && !responseMeta.isEmpty()) {
            inputs.setToolResponseMeta(responseMeta);
        }
        String content = formatToolResultContent(unwrapToolResult(result));
        ToolMessage toolMessage = ToolMessage.builder()
                .content(content)
                .toolCallId(toolCall.getId())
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
                        duplexAgent.getDuplexController());
            } else if (ctx.getAgent() instanceof DuplexHostAgent host) {
                DuplexControllerApi api = host.getDuplexController();
                if (api != null) {
                    kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_DUPLEX_API_KWARG, api);
                }
                if (api instanceof Controller controller) {
                    kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_CONTROLLER_KWARG, controller);
                }
            } else if (ctx.getAgent() instanceof com.openjiuwen.core.singleagent.BaseAgent baseAgent) {
                kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_HOST_AGENT_KWARG, baseAgent);
            }
            if (mcpAsyncTaskResultSink != null) {
                kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_SINK_KWARG, mcpAsyncTaskResultSink);
            }
            kwargs.put(McpAsyncTaskContracts.MCP_ASYNC_TASK_PROMPTS_KWARG, mcpAsyncTaskPromptConfig);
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

    private static Object invokeToolDirect(
            Tool tool,
            Map<String, Object> toolArgs,
            Session session,
            Map<String, Object> kwargs
    ) throws Exception {
        if (session != null) {
            SessionContextHolder.setCurrentSession(session);
        }
        try {
            return tool.invoke(toolArgs, kwargs);
        } finally {
            SessionContextHolder.clearCurrentSession();
        }
    }

    private Tool resolveMcpToolByName(String toolName, String tag) {
        for (Object ability : list()) {
            if (!(ability instanceof McpServerConfig mcpServer)) {
                continue;
            }
            try {
                String toolId = com.openjiuwen.core.runner.resourcemanager.ToolMgr.generateMcpToolId(
                        mcpServer.getServerId(),
                        mcpServer.getServerName(),
                        toolName
                );
                Tool directTool = getToolFromResourceMgr(toolId, tag);
                if (directTool != null && directTool.getCard() != null) {
                    return directTool;
                }
                Object toolsObj = Runner.resourceMgr().getMcpTool(
                        List.of(toolName),
                        null,
                        mcpServer.getServerName(),
                        null,
                        TagMatchStrategy.ALL,
                        true
                );
                if (toolsObj instanceof List<?> toolList) {
                    for (Object toolObj : toolList) {
                        if (toolObj instanceof Tool tool && tool.getCard() != null) {
                            return tool;
                        }
                    }
                }
            } catch (Exception e) {
                Loggers.AGENT.debug("Failed to resolve MCP tool {} from server {}: {}",
                        toolName, mcpServer.getServerName(), e.getMessage());
            }
        }
        return null;
    }

    private static Tool getToolFromResourceMgr(String toolId, String tag) {
        Object toolObj = tag != null && !tag.isBlank()
                ? Runner.resourceMgr().getTool(toolId, tag, TagMatchStrategy.ALL)
                : Runner.resourceMgr().getTool(toolId);
        return toolObj instanceof Tool tool ? tool : null;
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
            } catch (Exception ignored) {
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
            return null;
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
        } catch (Exception ignored) {
            return null;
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
            } catch (Exception ignored) {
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
}


