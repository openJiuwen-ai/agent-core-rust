/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.runner;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.SessionStreamRefRegistry;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventType;
import com.openjiuwen.core.singleagent.BaseAgent;

import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridge;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridgeRegistry;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

import io.modelcontextprotocol.spec.McpSchema;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskPromptConfig;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.async.progress.McpAsyncTaskPollFailures;
import com.openjiuwen.core.duplexagent.async.progress.McpAsyncTaskProgressEventPublisher;
import com.openjiuwen.core.foundation.tool.mcp.task.McpElicitSupport;

/**
 * Context for driving an async MCP task lifecycle on a background thread.
 * <p>
 * Provides methods to trigger LLM continuation rounds, report progress,
 * and deliver the final result through the controller event system
 * and the async result sink.
 */
public class McpAsyncTaskContext {

    /** Metadata key carrying the correlation id on continuation {@link InputEvent}s. */
    public static final String META_MCP_TASK_CORRELATION = "mcp_task_correlation";
    /** Metadata key carrying the originating async task id on continuation {@link InputEvent}s. */
    public static final String META_MCP_SOURCE_TASK = "mcp_source_task";

    /** Metadata key marking Path A / B / C continuation on {@link InputEvent}s. */
    public static final String META_MCP_INPUT_PATH = "mcp_input_path";
    public static final String MCP_INPUT_PATH_B = "path_b";
    public static final String MCP_INPUT_PATH_A = "path_a";
    /** Path C: virtual tool {@code submit_mcp_input_resp} (not implemented). */
    public static final String MCP_INPUT_PATH_C = "path_c";

    /**
     * Process-wide registry of live async MCP task contexts keyed by taskId.
     * <p>
     * Used for cancellation ({@code POST /chat/async-cancel/{taskId}}) and task lifecycle.
     */
    private static final Map<String, McpAsyncTaskContext> LIVE_CONTEXTS = new ConcurrentHashMap<>();

    private final String agentId;
    private final AgentSessionApi session;
    private final Controller controller;
    /** Preferred thin-shell host for LLM rounds ({@code agent.stream} → rust). */
    private final BaseAgent hostAgent;
    /** Thin-shell publish path (proxy); may be null when only a legacy controller is set. */
    private final DuplexControllerApi duplexApi;
    private final McpAsyncTaskResultSink sink;
    private final McpAsyncTaskPromptConfig promptConfig;

    /**
     * The async task id. Mutable: an mcp-task context is initially constructed
     * with a placeholder (the LLM call id), then rebound to the authoritative
     * mcp server taskId once {@code tools/call} returns it.
     */
    private String taskId;

    /** Set to true by {@link #cancel()} - tool bodies should poll {@link #isCancelled()}. */
    private final java.util.concurrent.atomic.AtomicBoolean cancelled =
            new java.util.concurrent.atomic.AtomicBoolean(false);

    /** The background thread running the tool body, captured for interruption. */
    private volatile Thread executorThread;

    private AsyncDelegationBridge delegationBridge;
    private volatile String pendingInputCorrelationId;

    public McpAsyncTaskContext(
            String agentId,
            AgentSessionApi session,
            Controller controller,
            String taskId,
            McpAsyncTaskResultSink sink) {
        this(agentId, session, controller, null, null, taskId, sink, McpAsyncTaskPromptConfig.DEFAULT);
    }

    public McpAsyncTaskContext(
            String agentId,
            AgentSessionApi session,
            Controller controller,
            String taskId,
            McpAsyncTaskResultSink sink,
            McpAsyncTaskPromptConfig promptConfig) {
        this(agentId, session, controller, null, null, taskId, sink, promptConfig);
    }

    public McpAsyncTaskContext(
            String agentId,
            AgentSessionApi session,
            Controller controller,
            BaseAgent hostAgent,
            String taskId,
            McpAsyncTaskResultSink sink,
            McpAsyncTaskPromptConfig promptConfig) {
        this(agentId, session, controller, hostAgent, null, taskId, sink, promptConfig);
    }

    public McpAsyncTaskContext(
            String agentId,
            AgentSessionApi session,
            Controller controller,
            BaseAgent hostAgent,
            DuplexControllerApi duplexApi,
            String taskId,
            McpAsyncTaskResultSink sink,
            McpAsyncTaskPromptConfig promptConfig) {
        this.agentId = agentId;
        this.session = session;
        this.controller = controller;
        this.hostAgent = hostAgent;
        this.duplexApi = duplexApi;
        this.taskId = taskId;
        this.sink = sink;
        this.promptConfig = promptConfig != null ? promptConfig : McpAsyncTaskPromptConfig.DEFAULT;
        if (taskId != null) {
            LIVE_CONTEXTS.put(taskId, this);
        }
        acquireAsyncSessionHold();
    }

    private void acquireAsyncSessionHold() {
        if (session != null) {
            SessionStreamRefRegistry.acquire(session.getSessionId());
        }
    }

    public String getAgentId() { return agentId; }

    public AgentSessionApi getSession() { return session; }

    public Controller getController() { return controller; }

    public String getTaskId() { return taskId; }

    public McpAsyncTaskResultSink getSink() { return sink; }

    public McpAsyncTaskPromptConfig getPromptConfig() { return promptConfig; }

    /**
     * Rebind this context's authoritative task id. Called after the mcp server
     * returns the real taskId (the context is initially registered under a
     * placeholder). Updates the LIVE_CONTEXTS registry atomically.
     */
    public void rebindTaskId(String newTaskId) {
        if (newTaskId == null || newTaskId.equals(this.taskId)) {
            return;
        }
        String oldTaskId = this.taskId;
        this.taskId = newTaskId;
        LIVE_CONTEXTS.put(newTaskId, this);
        if (oldTaskId != null) {
            LIVE_CONTEXTS.remove(oldTaskId, this);
        }
        if (delegationBridge != null) {
            AsyncDelegationBridge updated = AsyncDelegationBridge.builder()
                    .saSessionId(delegationBridge.getSaSessionId())
                    .delegateSessionId(delegationBridge.getDelegateSessionId())
                    .remoteAgentId(delegationBridge.getRemoteAgentId())
                    .a2aTaskId(delegationBridge.getA2aTaskId())
                    .mcpTaskId(newTaskId)
                    .delegateCallId(delegationBridge.getDelegateCallId())
                    .build();
            delegationBridge = updated;
            AsyncDelegationBridgeRegistry.register(updated);
        }
    }

    public void bindDelegationBridge(AsyncDelegationBridge bridge) {
        this.delegationBridge = bridge;
        if (bridge != null && taskId != null) {
            AsyncDelegationBridgeRegistry.register(bridge);
        }
    }

    /**
     * Rebind the live A2A task id after resume handoff so delegated progress settles on the
     * current SA stream instead of a completed first-turn task.
     */
    public void refreshDelegationA2aTaskId(String a2aTaskId) {
        if (delegationBridge == null || a2aTaskId == null || a2aTaskId.isBlank()) {
            return;
        }
        if (a2aTaskId.equals(delegationBridge.getA2aTaskId())) {
            return;
        }
        delegationBridge = AsyncDelegationBridge.builder()
                .saSessionId(delegationBridge.getSaSessionId())
                .delegateSessionId(delegationBridge.getDelegateSessionId())
                .remoteAgentId(delegationBridge.getRemoteAgentId())
                .a2aTaskId(a2aTaskId)
                .mcpTaskId(delegationBridge.getMcpTaskId() != null ? delegationBridge.getMcpTaskId() : taskId)
                .delegateCallId(delegationBridge.getDelegateCallId())
                .build();
        AsyncDelegationBridgeRegistry.register(delegationBridge);
    }

    public AsyncDelegationBridge getDelegationBridge() {
        return delegationBridge;
    }

    public boolean isDelegatedMode() {
        return delegationBridge != null && delegationBridge.isDelegated();
    }

    public void markPendingInputCorrelation(String correlationId) {
        this.pendingInputCorrelationId = correlationId;
    }

    public String getPendingInputCorrelationId() {
        return pendingInputCorrelationId;
    }

    /**
     * Look up a live async task context by task id (e.g. an mcp taskId carried
     * by an LLM "return to old task" call). Returns {@code null} when no live
     * context is registered under that id (caller should start a new task).
     */
    public static McpAsyncTaskContext findLiveContext(String taskId) {
        if (taskId == null) {
            return null;
        }
        McpAsyncTaskContext ctx = LIVE_CONTEXTS.get(taskId);
        return ctx != null && !ctx.isCancelled() ? ctx : null;
    }

    // ==================== Cancellation ====================

    /**
     * Bind the currently-running background thread so {@link #cancel()} can
     * interrupt it. Called by the async execution wrapper on entry.
     */
    public void bindExecutorThread() {
        this.executorThread = Thread.currentThread();
    }

    /**
     * @return {@code true} if this context has been cancelled.
     */
    public boolean isCancelled() {
        return cancelled.get();
    }

    /**
     * Cancel this tool: flag it and interrupt the executor thread. Tool bodies
     * should cooperatively poll {@link #isCancelled()} or react to
     * {@link InterruptedException}.
     */
    public void cancel() {
        if (cancelled.compareAndSet(false, true)) {
            Loggers.AGENT.info("[MCP-ASYNC-TASK] cancel taskId={}, sessionId={}",
                    taskId, session != null ? session.getSessionId() : "?");
            Thread t = executorThread;
            if (t != null) {
                t.interrupt();
            }
        }
    }

    /**
     * Look up a live async tool context by task id and cancel it.
     *
     * @param taskId the tool call id
     * @return {@code true} if a live context was found and cancelled
     */
    public static boolean cancelByTaskId(String taskId) {
        if (taskId == null) {
            return false;
        }
        McpAsyncTaskContext ctx = LIVE_CONTEXTS.get(taskId);
        if (ctx == null) {
            return false;
        }
        ctx.cancel();
        return true;
    }

    /**
     * Remove this context from the live registry (called on completion/failure).
     */
    public void unregister() {
        if (taskId != null) {
            LIVE_CONTEXTS.remove(taskId, this);
            AsyncDelegationBridgeRegistry.remove(taskId);
        }
        releaseAsyncSessionHold();
    }

    private void releaseAsyncSessionHold() {
        if (session == null) {
            return;
        }
        int remaining = SessionStreamRefRegistry.release(session.getSessionId());
        if (remaining == 0 && session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.flushCheckpointIfIdle();
        }
    }

    // ==================== LLM continuation ====================

    /**
     * Trigger a new LLM round on the same session and block until the round
     * completes, returning the assistant's answer text.
     * <p>
     * Used by {@link #complete(Object)} to phrase the terminal reply. For
     * {@code input_required}, use {@link #requestLlmRoundForInput} instead.
     *
     * @param prompt the supplementary prompt fed to the LLM as a new user input
     * @return the LLM answer text (never {@code null}; empty string on failure)
     */
    public String requestLlmRound(String prompt) {
        return requestLlmRoundInternal(prompt, UUID.randomUUID().toString(), null, null);
    }

    /**
     * Trigger an LLM round for MCP {@code input_required} (Path A), carrying a fixed
     * {@code correlationId} and an optional JsonDataFrame template with {@code input_resp: null}.
     */
    public String requestLlmRoundForInput(
            String prompt,
            String correlationId,
            McpSchema.ElicitRequest elicitRequest) {
        if (correlationId == null || correlationId.isBlank()) {
            throw new IllegalArgumentException("correlationId is required for input_resp routing");
        }
        java.util.Map<String, Object> jsonTemplate = buildInputRequiredTemplate(elicitRequest, null);
        return requestLlmRoundInternal(
                prompt,
                correlationId,
                List.of(new DataFrame.JsonDataFrame(jsonTemplate)),
                MCP_INPUT_PATH_A);
    }

    /**
     * Trigger an LLM round for MCP {@code input_required} (Path B): pseudo-user event
     * that steers the LLM to invoke the same MCP tool with {@code input_resp} in arguments.
     * Completion is handled by {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail#beforeToolCall} ({@code _skip_tool}), not
     * {@link com.openjiuwen.core.foundation.tool.mcp.McpTool#invoke} alone.
     *
     * <p>Path C (not implemented): virtual tool {@code submit_mcp_input_resp} and
     * {@link #MCP_INPUT_PATH_C}; see {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail}.
     */
    public String requestLlmRoundForInputPathB(
            String prompt,
            String correlationId,
            String toolName,
            McpSchema.ElicitRequest elicitRequest) {
        if (correlationId == null || correlationId.isBlank()) {
            throw new IllegalArgumentException("correlationId is required for input_resp routing");
        }
        java.util.Map<String, Object> jsonTemplate = buildInputRequiredTemplate(elicitRequest, toolName);
        return requestLlmRoundInternal(
                prompt,
                correlationId,
                List.of(new DataFrame.JsonDataFrame(jsonTemplate)),
                MCP_INPUT_PATH_B);
    }

    private static java.util.Map<String, Object> buildInputRequiredTemplate(
            McpSchema.ElicitRequest elicitRequest,
            String toolName) {
        java.util.Map<String, Object> jsonTemplate = new java.util.LinkedHashMap<>();
        jsonTemplate.put("type", toolName != null ? "mcp_input_required_path_b" : "mcp_input_required");
        jsonTemplate.put("message", elicitRequest != null ? elicitRequest.message() : "");
        jsonTemplate.put("requestedSchema", McpElicitSupport.requestedSchema(elicitRequest));
        if (toolName != null) {
            jsonTemplate.put("tool_name", toolName);
        }
        jsonTemplate.put("input_resp", null);
        return jsonTemplate;
    }

    private String requestLlmRoundInternal(
            String prompt,
            String correlationId,
            List<DataFrame> extraFrames,
            String inputPath) {
        if (hostAgent == null && controller == null) {
            throw new IllegalStateException("McpAsyncTaskContext has no host agent or controller; "
                    + "MCP async tasks require a duplex host");
        }

        boolean streamWasClosed = session != null && TaskScopedAgentSessionApi.streamEmitterIsClosed(session);
        TaskScopedAgentSessionApi.reopenStreamIfNeeded(session);

        boolean viaAgent = hostAgent != null && session instanceof Session;
        Loggers.AGENT.info(
                "[MCP-ASYNC-TASK] requestLlmRound sessionId={}, taskId={}, correlationId={}, path={}, streamWasClosed={}, via={}",
                session != null ? session.getSessionId() : "?",
                taskId,
                correlationId,
                inputPath,
                streamWasClosed,
                viaAgent ? "agent.stream" : "controller.stream");

        if (viaAgent) {
            return requestLlmRoundViaHostAgent(prompt, correlationId, extraFrames, inputPath);
        }
        return requestLlmRoundViaController(prompt, correlationId, extraFrames, inputPath);
    }

    /**
     * Thin-shell path: {@code hostAgent.stream(Map)} → rust JNI duplex stream,
     * avoiding {@code getController()} / Java EventQueue init.
     * <p>
     * Text frames fold into {@code query}; Json frames are attached under
     * {@code mcp_input_template} (Path A/B elicit template) so the prompt text
     * remains the primary LLM signal (same as the legacy InputEvent layout).
     */
    private String requestLlmRoundViaHostAgent(
            String prompt,
            String correlationId,
            List<DataFrame> extraFrames,
            String inputPath) {
        Session streamSession = (Session) session;
        Map<String, Object> inputs = new LinkedHashMap<>();
        StringBuilder query = new StringBuilder(prompt != null ? prompt : "");
        List<Map<String, Object>> jsonTemplates = new ArrayList<>();
        if (extraFrames != null) {
            for (DataFrame frame : extraFrames) {
                if (frame instanceof DataFrame.TextDataFrame textDf
                        && textDf.text() != null
                        && !textDf.text().isBlank()) {
                    query.append('\n').append(textDf.text());
                } else if (frame instanceof DataFrame.JsonDataFrame jsonDf
                        && jsonDf.data() != null) {
                    jsonTemplates.add(new LinkedHashMap<>(jsonDf.data()));
                }
            }
        }
        inputs.put("query", query.toString());
        inputs.put(META_MCP_TASK_CORRELATION, correlationId);
        inputs.put(META_MCP_SOURCE_TASK, taskId);
        if (inputPath != null) {
            inputs.put(META_MCP_INPUT_PATH, inputPath);
        }
        if (jsonTemplates.size() == 1) {
            inputs.put("mcp_input_template", jsonTemplates.get(0));
        } else if (jsonTemplates.size() > 1) {
            inputs.put("mcp_input_templates", jsonTemplates);
        }
        return drainStreamForAnswer(hostAgent.stream(inputs, streamSession, List.of(StreamMode.OUTPUT)));
    }

    private String requestLlmRoundViaController(
            String prompt,
            String correlationId,
            List<DataFrame> extraFrames,
            String inputPath) {
        if (controller == null) {
            throw new IllegalStateException("McpAsyncTaskContext has no controller for legacy stream path");
        }
        List<DataFrame> inputData = new ArrayList<>();
        inputData.add(new DataFrame.TextDataFrame(prompt != null ? prompt : ""));
        if (extraFrames != null) {
            inputData.addAll(extraFrames);
        }
        InputEvent inputEvent = new InputEvent(inputData);
        inputEvent.getMetadata().put(META_MCP_TASK_CORRELATION, correlationId);
        inputEvent.getMetadata().put(META_MCP_SOURCE_TASK, taskId);
        if (inputPath != null) {
            inputEvent.getMetadata().put(META_MCP_INPUT_PATH, inputPath);
        }
        return drainStreamForAnswer(controller.stream(inputEvent, session, List.of(StreamMode.OUTPUT)));
    }

    /**
     * Deliver the final result of the MCP async task. Runs a final LLM round so
     * the agent can phrase the conclusion, then publishes it via the sink.
     *
     * @param finalResult the MCP task's final result payload
     */
    public void complete(Object finalResult) {
        String resultText = finalResult != null ? String.valueOf(finalResult) : "";
        if (isDelegatedMode()) {
            publishDelegatedProgress(Map.of(
                    "stage", RemoteDelegationProgressPayload.STAGE_COMPLETED,
                    "message", resultText));
            AsyncDelegationBridgeRegistry.remove(taskId);
            return;
        }
        try {
            // Forbid tool calls in the final phrasing round - otherwise the LLM,
            // seeing prior MCP task tool calls in the shared history, may call tools
            // again and recurse.
            String reply = requestLlmRound(McpAsyncTaskPromptBuilder.buildCompletePrompt(promptConfig, resultText));
            if (sink != null) {
                String toPublish = reply != null && !reply.isBlank() ? reply : resultText;
                sink.publish(session.getSessionId(), Map.of(
                        "stage", "completed",
                        "message", toPublish));
            }
        } catch (RuntimeException e) {
            Loggers.AGENT.error("[MCP-ASYNC-TASK] complete failed taskId={}: {}", taskId, e.getMessage());
            if (sink != null) {
                sink.publish(session.getSessionId(), Map.of(
                        "stage", "completed",
                        "message", resultText));
            }
        }
    }

    /**
     * Deliver a cancelled MCP async task. Runs a final LLM round so the agent can
     * inform the user, then publishes via the sink ({@code stage=cancelled}).
     *
     * @param reason cancellation reason from server {@code statusMessage}
     */
    public void cancelled(String reason) {
        String reasonText = reason != null && !reason.isBlank() ? reason : "MCP task cancelled";
        if (isDelegatedMode()) {
            publishDelegatedProgress(Map.of(
                    "stage", RemoteDelegationProgressPayload.STAGE_CANCELLED,
                    "message", reasonText));
            // Bridge removal deferred until McpTaskProgressNotifyRail completes A2A settle (scheme 2).
            return;
        }
        try {
            String reply = requestLlmRound(McpAsyncTaskPromptBuilder.buildCancelledPrompt(promptConfig, reasonText));
            if (sink != null) {
                String toPublish = reply != null && !reply.isBlank() ? reply : reasonText;
                sink.publish(session.getSessionId(), Map.of(
                        "stage", "cancelled",
                        "message", toPublish));
            }
        } catch (RuntimeException e) {
            Loggers.AGENT.error("[MCP-ASYNC-TASK] cancelled failed taskId={}: {}", taskId, e.getMessage());
            if (sink != null) {
                sink.publish(session.getSessionId(), Map.of(
                        "stage", "cancelled",
                        "message", reasonText));
            }
        }
    }

    /**
     * Deliver a failed MCP async task. In delegated mode runs a final DA progress round
     * ({@code stage=failed}) that settles A2A to SA with a terminal error answer.
     *
     * @param reason failure reason (e.g. poll-time {@code getTask} error)
     */
    public void failed(String reason) {
        String reasonText = reason != null && !reason.isBlank() ? reason : "MCP task failed";
        if (isDelegatedMode()) {
            publishDelegatedProgress(Map.of(
                    "stage", RemoteDelegationProgressPayload.STAGE_FAILED,
                    "message", reasonText));
            AsyncDelegationBridgeRegistry.remove(taskId);
            return;
        }
        try {
            String reply = requestLlmRound(McpAsyncTaskPromptBuilder.buildFailedPrompt(promptConfig, reasonText));
            if (sink != null) {
                String toPublish = reply != null && !reply.isBlank() ? reply : reasonText;
                sink.publish(session.getSessionId(), Map.of(
                        "stage", "failed",
                        "message", toPublish));
            }
        } catch (RuntimeException e) {
            Loggers.AGENT.error("[MCP-ASYNC-TASK] failed terminal round taskId={}: {}", taskId, e.getMessage());
            if (sink != null) {
                sink.publish(session.getSessionId(), Map.of(
                        "stage", "failed",
                        "message", reasonText));
            }
        }
    }

    /**
     * Report intermediate progress to the frontend via the sink.
     *
     * @param progress the progress payload
     */
    public void reportProgress(Object progress) {
        if (isDelegatedMode() && progress instanceof Map<?, ?> rawMap) {
            publishDelegatedProgress(rawMap);
            return;
        }
        if (sink == null) {
            return;
        }
        try {
            sink.publish(session.getSessionId(), progress);
        } catch (RuntimeException e) {
            Loggers.AGENT.warn("[MCP-ASYNC-TASK] reportProgress failed taskId={}: {}",
                    taskId, e.getMessage());
        }
    }

    private void publishDelegatedProgress(Map<?, ?> rawMap) {
        if (delegationBridge == null || session == null) {
            return;
        }
        DuplexControllerApi duplexApi = resolveDuplexApi();
        if (duplexApi == null && controller == null) {
            return;
        }
        Map<String, Object> enriched = new LinkedHashMap<>();
        rawMap.forEach((key, value) -> enriched.put(String.valueOf(key), value));
        enriched.putIfAbsent("sessionId", delegationBridge.getSaSessionId());
        enriched.putIfAbsent("source_agent", delegationBridge.getRemoteAgentId());
        String a2aTaskId = resolveLatestA2aTaskId();
        if (a2aTaskId != null) {
            enriched.put("a2a_task_id", a2aTaskId);
        }
        enriched.putIfAbsent("mcp_task_id", taskId);
        McpAsyncTaskProgressPayload payload = McpAsyncTaskProgressPayload.fromProgressMap(enriched);
        if (payload == null) {
            Loggers.AGENT.warning("[MCP-ASYNC-TASK] skip delegated progress publish taskId={}: invalid payload",
                    taskId);
            return;
        }
        try {
            if (duplexApi != null) {
                McpAsyncTaskProgressEventPublisher.publish(duplexApi, session, payload);
            } else {
                McpAsyncTaskProgressEventPublisher.publish(controller, session, payload);
            }
        } catch (RuntimeException e) {
            Loggers.AGENT.warn("[MCP-ASYNC-TASK] publishDelegatedProgress failed taskId={}: {}",
                    taskId, e.getMessage());
        }
    }

    private DuplexControllerApi resolveDuplexApi() {
        if (duplexApi != null) {
            return duplexApi;
        }
        if (hostAgent instanceof DuplexHostAgent host) {
            DuplexControllerApi fromHost = host.getDuplexController();
            if (fromHost != null) {
                return fromHost;
            }
        }
        if (controller instanceof DuplexControllerApi duplex) {
            return duplex;
        }
        return null;
    }

    private String resolveLatestA2aTaskId() {
        if (taskId != null) {
            AsyncDelegationBridge fromRegistry = AsyncDelegationBridgeRegistry.getByMcpTaskId(taskId);
            if (fromRegistry != null
                    && fromRegistry.getA2aTaskId() != null
                    && !fromRegistry.getA2aTaskId().isBlank()) {
                return fromRegistry.getA2aTaskId();
            }
        }
        if (delegationBridge != null
                && delegationBridge.getA2aTaskId() != null
                && !delegationBridge.getA2aTaskId().isBlank()) {
            return delegationBridge.getA2aTaskId();
        }
        return null;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
    }

    /**
     * Report a failure to the frontend via the sink.
     *
     * @param error the failure cause
     */
    public void fail(Throwable error) {
        if (isDelegatedMode()) {
            failed(McpAsyncTaskPollFailures.resolveMessage(error));
            return;
        }
        if (sink == null) {
            return;
        }
        try {
            sink.publishError(session.getSessionId(), error);
        } catch (RuntimeException e) {
            Loggers.AGENT.warn("[MCP-ASYNC-TASK] publishError failed taskId={}: {}",
                    taskId, e.getMessage());
        }
    }

    // ==================== Internal ====================

    /**
     * Consume the controller stream until the ALL_TASKS_PROCESSED sentinel,
     * accumulating the answer text.
     * <p>
     * The answer may arrive in two forms:
     * <ul>
     *   <li>{@code llm_output} {@link OutputSchema} deltas (streamed token chunks
     *       with {@code content}/{@code result_type=answer}) - concatenated.</li>
     *   <li>{@code task_completion} {@link ControllerOutputChunk} carrying the full
     *       {@code output} when the answer wasn't streamed.</li>
     * </ul>
     * Streaming deltas take precedence; if any were captured we return them and
     * ignore the (possibly omitted) completion output.
     */
    private String drainStreamForAnswer(Iterator<Object> stream) {
        StringBuilder streamed = new StringBuilder();
        String completionOutput = null;
        int chunkCount = 0;
        while (stream.hasNext()) {
            Object chunk = stream.next();
            chunkCount++;
            if (chunk instanceof ControllerOutputChunk controllerChunk) {
                ControllerOutputPayload payload = controllerChunk.getControllerPayload();
                Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} ControllerOutputChunk type={}, payload.dataSize={}",
                        chunkCount,
                        payload != null ? payload.getType() : "null",
                        payload != null && payload.getData() != null ? payload.getData().size() : 0);
                if (payload != null && payload.getData() != null) {
                    for (int i = 0; i < payload.getData().size(); i++) {
                        DataFrame df = payload.getData().get(i);
                        Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} data[{}] class={}",
                                chunkCount, i, df != null ? df.getClass().getName() : "null");
                        if (df instanceof DataFrame.JsonDataFrame jsonDf) {
                            Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} JsonDataFrame keys={}",
                                    chunkCount, jsonDf.data() != null ? jsonDf.data().keySet() : "null");
                        }
                        if (df instanceof DataFrame.TextDataFrame textDf) {
                            Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} TextDataFrame text='{}' len={}",
                                    chunkCount, textDf.text(), textDf.text() != null ? textDf.text().length() : 0);
                        }
                    }
                }
                if (payload != null
                        && ControllerOutputPayload.ALL_TASKS_PROCESSED.equals(payload.getType())) {
                    Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} ALL_TASKS_PROCESSED, breaking", chunkCount);
                    break;
                }
                String text = extractAnswerText(controllerChunk);
                if (text != null && !text.isBlank() && completionOutput == null) {
                    completionOutput = text;
                    Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} captured completionOutput len={}", chunkCount, text.length());
                }
                continue;
            }
            if (chunk instanceof OutputSchema schema) {
                Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} OutputSchema type={}, payloadClass={}",
                        chunkCount, schema.getType(),
                        schema.getPayload() != null ? schema.getPayload().getClass().getSimpleName() : "null");
                String delta = extractLlmOutputDelta(schema);
                if (delta != null && !delta.isBlank()) {
                    streamed.append(delta);
                    Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} appended delta len={}", chunkCount, delta.length());
                }
            } else if (chunk instanceof AgentStreamEvent agentEvent) {
                Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} AgentStreamEvent type={}, payloadKeys={}, text='{}'",
                        chunkCount, agentEvent.getType(),
                        agentEvent.getPayload() != null ? agentEvent.getPayload().keySet() : "null",
                        agentEvent.getText());
                if (agentEvent.getType() == AgentStreamEventType.TEXT_BLOCK_DELTA) {
                    String text = agentEvent.getText();
                    if (text != null && !text.isBlank()) {
                        streamed.append(text);
                        Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} TEXT_BLOCK_DELTA appended len={}",
                                chunkCount, text.length());
                    }
                } else if (agentEvent.getType() == AgentStreamEventType.AGENT_RESULT
                        && completionOutput == null) {
                    String text = extractAgentResultText(agentEvent);
                    if (text != null && !text.isBlank()) {
                        completionOutput = text;
                        Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} AGENT_RESULT captured len={}",
                                chunkCount, text.length());
                    }
                }
            } else {
                Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] chunk#{} unknown type={}", chunkCount,
                        chunk != null ? chunk.getClass().getName() : "null");
            }
        }
        Loggers.AGENT.debug("[MCP-ASYNC-DRAIN] total chunks={}, streamedLen={}, completionLen={}",
                chunkCount, streamed.length(),
                completionOutput != null ? completionOutput.length() : 0);
        if (streamed.length() > 0) {
            return streamed.toString();
        }
        return completionOutput != null ? completionOutput : "";
    }

    /**
     * Extract the streamed text delta from an {@code llm_output} (or answer)
     * {@link OutputSchema}.
     */
    private static String extractLlmOutputDelta(OutputSchema schema) {
        if (schema == null) {
            return null;
        }
        String type = schema.getType();
        if (!"llm_output".equals(type) && !"answer".equals(type)) {
            return null;
        }
        Object payload = schema.getPayload();
        if (!(payload instanceof Map<?, ?> payloadMap)) {
            return null;
        }
        Object content = payloadMap.get("content");
        if (content != null && !String.valueOf(content).isBlank()) {
            return String.valueOf(content);
        }
        Object output = payloadMap.get("output");
        return output != null && !String.valueOf(output).isBlank() ? String.valueOf(output) : null;
    }

    /**
     * Extract answer text from an {@link AgentStreamEventType#AGENT_RESULT} event.
     * Non-streaming LLM rounds emit the final invoke payload here instead of
     * {@code llm_output} deltas or a populated {@code task_completion} frame.
     */
    @SuppressWarnings("unchecked")
    private static String extractAgentResultText(AgentStreamEvent event) {
        if (event == null || event.getPayload() == null) {
            return null;
        }
        Object result = event.getPayload().get("result");
        if (!(result instanceof Map<?, ?> resultMap)) {
            return result != null ? String.valueOf(result) : null;
        }
        for (String key : new String[]{"output", "response", "content", "text"}) {
            Object value = resultMap.get(key);
            if (value != null && !String.valueOf(value).isBlank()) {
                return String.valueOf(value);
            }
        }
        return null;
    }

    private static String extractAnswerText(ControllerOutputChunk chunk) {
        ControllerOutputPayload payload = chunk.getControllerPayload();
        if (payload == null) {
            return null;
        }
        if (!EventType.TASK_COMPLETION.getValue().equals(payload.getType())) {
            return null;
        }
        if (payload.getData() == null) {
            return null;
        }
        for (DataFrame frame : payload.getData()) {
            if (frame instanceof DataFrame.JsonDataFrame jsonFrame && jsonFrame.data() != null) {
                Object output = jsonFrame.data().get("output");
                if (output != null && !String.valueOf(output).isBlank()) {
                    return String.valueOf(output);
                }
                Object content = jsonFrame.data().get("content");
                if (content != null && !String.valueOf(content).isBlank()) {
                    return String.valueOf(content);
                }
            }
            if (frame instanceof DataFrame.TextDataFrame textFrame
                    && textFrame.text() != null
                    && !textFrame.text().isBlank()) {
                return textFrame.text();
            }
        }
        return null;
    }

    @Override
    public String toString() {
        return "McpAsyncTaskContext{agentId='" + agentId + "', sessionId='"
                + session.getSessionId() + "', taskId='" + taskId + "'}";
    }
}