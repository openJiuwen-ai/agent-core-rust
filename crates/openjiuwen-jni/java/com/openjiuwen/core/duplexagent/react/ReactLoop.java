/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ContextWindow;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.context.SessionHistoryLoader;
import com.openjiuwen.core.duplexagent.matcher.MatcherQueryUtils;
import com.openjiuwen.core.duplexagent.matcher.coordinator.LlmPendingResult;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.foundation.llm.Model;
import com.openjiuwen.core.duplexagent.ua.NoOpUaCommitListener;
import com.openjiuwen.core.duplexagent.ua.UaCommitHelper;
import com.openjiuwen.core.duplexagent.ua.UaCommitListener;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSinkSource;
import com.openjiuwen.core.duplexagent.base.RemoteToolStreamTracker;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationHandoff;
import com.openjiuwen.core.duplexagent.schema.ReactRoundContext;
import com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationEventPublisher;
import com.openjiuwen.core.duplexagent.delegation.InFlightCompletedToolStore;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.GatedToolCall;
import com.openjiuwen.core.duplexagent.schema.GatedToolCallKeys;
import com.openjiuwen.core.duplexagent.schema.GatedToolCallRegistry;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.duplexagent.delegation.InFlightDelegationRegistry;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.duplexagent.delegation.SupersededHostTaskStore;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.InvokeInputs;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;
import com.openjiuwen.core.singleagent.rail.RailExecutor;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventEmitter;
import com.openjiuwen.core.duplexagent.stream.AgentStreamSessionSupport;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.stream.Collectors;
import com.openjiuwen.core.duplexagent.schema.MessageStamper;

/**
 * Java ReAct surface used by the duplex thin-shell.
 * <p>
 * <b>Rust-live role (Phase-3c hollow):</b> this class is a <em>shell</em> —
 * type for {@code createReactLoop} / possible subclasses, plus static TLS
 * forwarders ({@link #isBackgroundCompletionRound()}, {@link #bindTaskScope}, …)
 * that rails and demo code call. The real invoke/stream engine is rust
 * ({@code DuplexReActAgent} → JNI) when the rust handle is live; Java
 * {@link #run} / {@link #runFromPending} are not entered on that path.
 * <p>
 * <b>Java-legacy role:</b> when {@code ensureJavaOrchestrationReady()} wires
 * {@code ReActTaskExecutor} / {@code RoutingEventHandler}, the instance engine
 * below ({@link #run}, {@link #invokePlanModelOnly}, …) still runs. Keep the
 * body intact as the fallback until BBP smoke shows zero
 * {@code runtime=java-legacy}.
 * <p>
 * Subclasses may override {@link #prepareModelContext} and {@link #addMessagesToContext}
 * for orchestration-aware context customization.
 */
public class ReactLoop {

    /** Session global flag: {@code llm_output} chunks were written during this ReAct run. */
    public static final String REACT_LLM_OUTPUT_STREAMED = "_react_llm_output_streamed";

    /** Set on {@link AgentCallbackContext#getExtra()} when tool results were persisted by a rail/hook. */
    static final String REACT_TOOL_RESULTS_PERSISTED = "react_tool_results_persisted";

    /**
     * Optional assistant text for {@link UaCommitHelper#commitTaPair} when force-finish flushes
     * {@code stagingT} without a model assistant message (e.g. navi pending speak rail).
     */
    public static final String FORCE_FINISH_TA_ASSISTANT = "force_finish_ta_assistant";

    private static final int LOG_PREVIEW_MAX = 200;

    protected final ReactRuntimeConfig runtimeConfig;
    /**
     * Lazy: constructed on first java-legacy engine entry. Rust-live thin-shell
     * never needs a Java {@link Model}.
     */
    private volatile Model model;
    private volatile boolean sessionUaAtomicityEnabled;
    private volatile UaCommitListener uaCommitListener = new NoOpUaCommitListener();

    public ReactLoop(ReactRuntimeConfig runtimeConfig) {
        this.runtimeConfig = runtimeConfig;
        ReActAgentConfig config = runtimeConfig.getReactConfig();
        if (config.getModelClientConfig() == null) {
            throw new IllegalStateException("model_client_config is required");
        }
        // Defer new Model(...) until resolveModel() — agent construction on the
        // rust-live path only needs this type + static TLS helpers.
    }

    /** Java-legacy Model client; created once on first engine use. */
    private Model resolveModel() {
        Model existing = model;
        if (existing != null) {
            return existing;
        }
        synchronized (this) {
            if (model == null) {
                ReActAgentConfig config = runtimeConfig.getReactConfig();
                model = new Model(config.getModelClientConfig(), config.getModelConfigObj());
            }
            return model;
        }
    }

    /**
     * Binds the current task id for {@link #addMessagesToContext} stamping on this worker thread.
     * Cleared by {@link #clearTaskScope()} in {@code finally}.
     */
    public static void bindTaskScope(String taskId) {
        ReactRoundContext.bindTaskScope(taskId);
    }

    /** Binds UA turn sequence for deferred commit on this worker thread. */
    public static void bindUaTurnSeq(int uaTurnSeq) {
        ReactRoundContext.bindUaTurnSeq(uaTurnSeq);
    }

    public static void bindBackgroundCompletionRound(boolean enabled) {
        ReactRoundContext.bindBackgroundCompletionRound(enabled);
    }

    public static boolean isBackgroundCompletionRound() {
        return ReactRoundContext.isBackgroundCompletionRound();
    }

    /** Binds remote-delegation progress stage from task metadata for rails/commit on this thread. */
    public static void bindRemoteDelegationProgressStage(String stage) {
        ReactRoundContext.bindRemoteDelegationProgressStage(stage);
    }

    public static String getRemoteDelegationProgressStage() {
        return ReactRoundContext.getRemoteDelegationProgressStage();
    }

    /** Binds remote-delegation progress payload from task metadata for rails on this thread. */
    public static void bindRemoteDelegationProgressPayload(RemoteDelegationProgressPayload payload) {
        ReactRoundContext.bindRemoteDelegationProgressPayload(payload);
    }

    public static RemoteDelegationProgressPayload getRemoteDelegationProgressPayload() {
        return ReactRoundContext.getRemoteDelegationProgressPayload();
    }

    /** Binds MCP async task progress payload from task routing metadata for rails on this thread. */
    public static void bindMcpAsyncTaskProgressPayload(McpAsyncTaskProgressPayload payload) {
        ReactRoundContext.bindMcpAsyncTaskProgressPayload(payload);
    }

    public static McpAsyncTaskProgressPayload getMcpAsyncTaskProgressPayload() {
        return ReactRoundContext.getMcpAsyncTaskProgressPayload();
    }

    /** Clears task-scoped stamping state for the current worker thread. */
    public static void clearTaskScope() {
        ReactRoundContext.clearTaskScope();
    }

    /** Visible to tests in this package for stamping round verification. */
    static void setStampRoundForTest(int iteration) {
        ReactRoundContext.setStampRound(iteration);
    }

    /** Wires session UA atomicity; full deferred commit behavior is applied in later migration steps. */
    public void configureUaAtomicity(boolean enabled, UaCommitListener listener) {
        this.sessionUaAtomicityEnabled = enabled;
        this.uaCommitListener = listener != null ? listener : new NoOpUaCommitListener();
    }

    public boolean isSessionUaAtomicityEnabled() {
        return sessionUaAtomicityEnabled;
    }

    public LlmPendingResult invokePlanModelOnly(
            Event event,
            AgentSessionApi session,
            ContextEngine contextEngine,
            AbilityManager abilityManager) {
        Loggers.AGENT.info(
                "[duplex-runtime] runtime=java-legacy op=react_loop.invokePlanModelOnly");
        try {
            String query = MatcherQueryUtils.extractQuery(event);
            ReActAgentConfig config = runtimeConfig.getReactConfig();
            // Prefer getContext: createContext reloads session checkpoint and would wipe
            // in-memory UA/TA commits (e.g. barge mock T/A) that are not yet saveContexts'd.
            ModelContext modelContext = resolveSharedModelContext(contextEngine, session);
            List<ToolInfo> tools = abilityManager.listToolInfo();
            AssistantMessage aiMessage = callModelSpeculative(modelContext, query, tools, config);
            return new LlmPendingResult(
                    aiMessage,
                    new UserMessage(query),
                    modelContext,
                    event);
        } catch (RuntimeException e) {
            throw e;
        } catch (Exception e) {
            String message = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            throw new RuntimeException("invokePlanModelOnly failed: " + message, e);
        }
    }

    /**
     * Shared session buffer for matcher speculative LLM — same as
     * {@link com.openjiuwen.core.duplexagent.matcher.MatcherResultHandler} /
     * {@link com.openjiuwen.core.duplexagent.delegation.InFlightPlaceholderService}.
     */
    private ModelContext resolveSharedModelContext(
            ContextEngine contextEngine, AgentSessionApi session) {
        ModelContext existing = contextEngine.getContext(null, session.getSessionId());
        if (existing != null) {
            return existing;
        }
        return contextEngine.createContext(
                null, session, resolveProcessorSpecs(), null, null);
    }

    public Map<String, Object> run(
            Map<String, Object> inputs,
            AgentSessionApi session,
            ContextEngine contextEngine,
            AbilityManager abilityManager,
            BaseAgent agentOwner,
            String agentTag) {
        Loggers.AGENT.info("[duplex-runtime] runtime=java-legacy op=react_loop.run");

        String query = requireQuery(inputs);
        ReActAgentConfig config = runtimeConfig.getReactConfig();
        ModelContext modelContext = isBackgroundCompletionRound()
                ? prepareModelContext(
                        contextEngine,
                        session,
                        query,
                        ContextCommitPolicy.LOOP,
                        resolveBackgroundContextIdForRound())
                : prepareModelContext(contextEngine, session, query);

        AgentCallbackContext ctx = buildCallbackContext(agentOwner, config, session, modelContext);
        ctx.getExtra().put(ReactRoundContext.CONTEXT_ENGINE_EXTRA_KEY, contextEngine);
        copyGateMetaFromInputs(ctx, inputs);
        prepareLlmStreamingSession(session);
        registerStreamEventEmitter(ctx, session, abilityManager);

        Map<String, Object> beforeInvokeResult = fireBeforeInvoke(agentOwner, ctx, query, inputs);
        if (beforeInvokeResult != null) {
            emitTerminalOutcome(ctx, resolveStreamEventEmitter(ctx), beforeInvokeResult);
            return beforeInvokeResult;
        }

        try {
            return executeLoop(ctx, modelContext, query, abilityManager, session, agentTag, config, 0, null, false);
        } catch (RuntimeException e) {
            throw e;
        } catch (Exception e) {
            String message = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            Loggers.AGENT.error("ReactLoop error: {}", message);
            throw new RuntimeException(e);
        } finally {
            contextEngine.saveContexts(session, null);
        }
    }

    /**
     * Continue ReAct from a concurrent {@link LlmPendingResult} (iteration 1 model already done).
     */
    public Map<String, Object> runFromPending(
            LlmPendingResult pending,
            AgentSessionApi session,
            ContextEngine contextEngine,
            AbilityManager abilityManager,
            BaseAgent agentOwner,
            String agentTag) {
        Loggers.AGENT.info("[duplex-runtime] runtime=java-legacy op=react_loop.runFromPending");
        if (pending == null || pending.getResponse() == null || pending.getContext() == null) {
            throw new IllegalArgumentException("LlmPendingResult with response and context is required");
        }

        ReActAgentConfig config = runtimeConfig.getReactConfig();
        // Prefer live shared buffer over the pending snapshot in case another path
        // held a stale reference; with invokePlanModelOnly using getContext these
        // are normally the same object.
        ModelContext live = contextEngine.getContext(null, session.getSessionId());
        ModelContext modelContext = live != null ? live : pending.getContext();
        String query = pending.getUserMessage() != null
                ? pending.getUserMessage().getContentAsString()
                : MatcherQueryUtils.extractQuery(pending.getEvent());

        boolean uaPairPreCommitted = false;
        if (sessionUaAtomicityEnabled) {
            commitLoopContext(session, modelContext, null);
            UaCommitHelper.commitUaPair(
                    modelContext,
                    query,
                    pending.getResponse(),
                    currentTaskId(),
                    currentUaTurnSeq(),
                    session.getSessionId(),
                    uaCommitListener);
            uaPairPreCommitted = true;
        } else {
            commitLoopContext(session, modelContext, query);
        }

        AgentCallbackContext ctx = buildCallbackContext(agentOwner, config, session, modelContext);
        ctx.getExtra().put(ReactRoundContext.CONTEXT_ENGINE_EXTRA_KEY, contextEngine);
        prepareLlmStreamingSession(session);
        registerStreamEventEmitter(ctx, session, abilityManager);

        Map<String, Object> beforeInvokeResult = fireBeforeInvoke(
                agentOwner, ctx, query, Map.of("query", query));
        if (beforeInvokeResult != null) {
            emitTerminalOutcome(ctx, resolveStreamEventEmitter(ctx), beforeInvokeResult);
            return beforeInvokeResult;
        }

        try {
            return executeLoop(
                    ctx,
                    modelContext,
                    query,
                    abilityManager,
                    session,
                    agentTag,
                    config,
                    0,
                    pending.getResponse(),
                    uaPairPreCommitted);
        } catch (RuntimeException e) {
            throw e;
        } catch (Exception e) {
            String message = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            Loggers.AGENT.error("ReactLoop runFromPending error: {}", message);
            throw new RuntimeException(e);
        } finally {
            contextEngine.saveContexts(session, null);
        }
    }

    private Map<String, Object> executeLoop(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            String query,
            AbilityManager abilityManager,
            AgentSessionApi session,
            String agentTag,
            ReActAgentConfig config,
            int startIteration,
            AssistantMessage firstAiMessage,
            boolean uaPairPreCommitted) throws Exception {

        RemoteToolStreamTracker streamTracker = new RemoteToolStreamTracker();
        AssistantMessage aiMessage = firstAiMessage;
        AgentStreamEventEmitter eventEmitter = resolveStreamEventEmitter(ctx);
        boolean pendingModelRailsFired = firstAiMessage == null;
        boolean uaPairCommitted = uaPairPreCommitted;
        boolean skipAssistantPersist = uaPairPreCommitted;
        List<ToolMessage> stagingT = null;
        int iterationLimit = resolveIterationLimit(config);
        Set<String> gatedResumeCallIds = Set.of();
        // Demo fills is_task via A2A meta; copyGateMetaFromInputs puts it on extra for DA rails.
        for (int iteration = startIteration; iteration < iterationLimit; iteration++) {
            Map<String, Object> superseded = forceFinishIfHostSuperseded(
                    ctx, session, stagingT, "iteration_start");
            if (superseded != null) {
                emitTerminalOutcome(ctx, eventEmitter, superseded);
                return superseded;
            }
            List<ToolInfo> tools = resolveToolsForRound(abilityManager);
            logTools(iteration, tools);
            Loggers.AGENT.info("ReactLoop iteration {}/{}", iteration + 1, iterationLimit);
            ctx.getExtra().put("react_user_query", query != null ? query : "");

            // Force-finish requested by AFTER_MODEL rails (e.g. StopAfterSaSpeaksNaviPendingRail)
            // must not skip [LLM-OUTPUT]: log the assistant decision first, then finish.
            Map<String, Object> forcedAfterModel = null;
            if (aiMessage == null) {
                AssistantMessage gatedResume = tryPrepareGatedToolResume(session, query);
                if (gatedResume != null) {
                    // Resume marker is internal —?never persist as U; restore human query for UA/LLM.
                    String restored = resolveGatedResumeUserQuery(session, query);
                    if (restored != null && !restored.isBlank()) {
                        query = restored;
                        ctx.getExtra().put("react_user_query", query);
                    }
                    aiMessage = gatedResume;
                    pendingModelRailsFired = true;
                    gatedResumeCallIds = toolCallIdsOf(gatedResume);
                    Loggers.AGENT.info(
                            "Gated tool resume: skip LLM, execute callIds={}, uaQuery={}",
                            gatedResumeCallIds,
                            query);
                } else {
                    stampModelCallIteration(ctx, iteration + 1);
                    // Deferred U* is only for the first model call before UA is committed.
                    // Re-injecting query on later iterations duplicates U after tool results
                    // (seen as …U, A+toolCalls, T, U—?on background-completion LLM-INPUT).
                    String deferredQuery = shouldDeferUserQuery(uaPairCommitted) ? query : null;
                    aiMessage = railedCallModel(
                            ctx, modelContext, tools, config, session, eventEmitter, streamTracker,
                            deferredQuery, stagingT, iteration);
                    if (aiMessage == null) {
                        Map<String, Object> forced = tryConsumeForceFinish(ctx);
                        if (forced != null) {
                            maybeCommitBackgroundProgressBeforeForceFinish(
                                    ctx, modelContext, query, null, forced, uaPairCommitted, session);
                            flushStagingTaPair(ctx, modelContext, stagingT, iteration, null);
                            emitTerminalOutcome(ctx, eventEmitter, forced);
                            return forced;
                        }
                        Map<String, Object> errorResult = buildResult("error", "Model call skipped without result");
                        emitTerminalOutcome(ctx, eventEmitter, errorResult);
                        return errorResult;
                    }
                    forcedAfterModel = tryConsumeForceFinish(ctx);
                }
            } else if (!pendingModelRailsFired) {
                pendingModelRailsFired = true;
                forcedAfterModel = completePendingModelWithAfterRail(
                        ctx, modelContext, tools, aiMessage, iteration,
                        shouldDeferUserQuery(uaPairCommitted) ? query : null,
                        stagingT);
            }

            List<ToolCall> validToolCalls = filterValidToolCalls(aiMessage.getToolCalls());
            validToolCalls = refineToolCallsBeforeExecution(validToolCalls, ctx, query);
            if (isBackgroundCompletionRound()
                    && !backgroundCompletionPolicy().allowsToolExecution()
                    && !validToolCalls.isEmpty()) {
                Loggers.AGENT.warning(
                        "Background completion round ignoring unexpected tool calls: {}",
                        formatToolCalls(validToolCalls));
                validToolCalls = List.of();
            }
            ctx.getExtra().put("react_user_query", query != null ? query : "");

            // Always log the assistant decision —?including when an AFTER_MODEL rail force-finishes
            // with input_required (SA speak after navi pending). Pending-handoff skips a second model
            // call, but planned toolCalls still must appear (INPUT alone is not reliable).
            boolean fromPendingReplay = firstAiMessage != null && iteration == startIteration;
            logLlmOutput(session, iteration + 1, fromPendingReplay, aiMessage, validToolCalls, ctx);

            boolean hostSuperseded = isCurrentHostSuperseded(session);
            // Planned toolCalls must still run when a newer UA turn committed T*A*.
            // Handoff: invoke first, then retire this FG host (do not abort A2A).
            if (hostSuperseded && validToolCalls.isEmpty()) {
                Map<String, Object> supersededAfterModel = forceFinishIfHostSuperseded(
                        ctx, session, stagingT, "after_model");
                if (supersededAfterModel != null) {
                    emitTerminalOutcome(ctx, eventEmitter, supersededAfterModel);
                    return supersededAfterModel;
                }
            }

            if (forcedAfterModel != null) {
                maybeCommitBackgroundProgressBeforeForceFinish(
                        ctx, modelContext, query, aiMessage, forcedAfterModel, uaPairCommitted, session);
                flushStagingTaPair(ctx, modelContext, stagingT, iteration, aiMessage);
                emitTerminalOutcome(ctx, eventEmitter, forcedAfterModel);
                return forcedAfterModel;
            }

            setStampRound(iteration);
            AssistantMessage assistantToPersist = AssistantMessage.builder()
                    .content(aiMessage.getContent())
                    .toolCalls(validToolCalls.isEmpty() ? null : validToolCalls)
                    .build();
            // Newer UA already committed T*A* for dangling tool_calls —?do not rewrite shared history.
            boolean skipPersistForHandoff = hostSuperseded && !validToolCalls.isEmpty();
            if (skipPersistForHandoff) {
                Loggers.AGENT.info(
                        "Host superseded: handoff-executing planned toolCalls without rewriting shared buffer "
                                + "taskId={}, toolCalls={}",
                        currentTaskId(),
                        formatToolCalls(validToolCalls));
                skipAssistantPersist = false;
            } else if (skipAssistantPersist) {
                skipAssistantPersist = false;
            } else if (sessionUaAtomicityEnabled && !uaPairCommitted) {
                if (isBackgroundCompletionRound()) {
                    commitBackgroundUaPairIfEnabled(ctx, modelContext, query, assistantToPersist);
                } else {
                    UaCommitHelper.commitUaPair(
                            modelContext,
                            query,
                            assistantToPersist,
                            currentTaskId(),
                            currentUaTurnSeq(),
                            session.getSessionId(),
                            uaCommitListener);
                }
                uaPairCommitted = true;
            } else if (sessionUaAtomicityEnabled && stagingT != null && !stagingT.isEmpty()) {
                if (isBackgroundCompletionRound()) {
                    commitBackgroundTaPairIfEnabled(modelContext, stagingT, assistantToPersist, iteration);
                } else {
                    UaCommitHelper.commitTaPair(
                            modelContext,
                            stagingT,
                            assistantToPersist,
                            currentTaskId(),
                            iteration);
                }
                stagingT = null;
            } else {
                addMessagesToContext(
                        modelContext,
                        List.of(assistantToPersist),
                        ContextWritePhase.ASSISTANT);
            }

            if (validToolCalls.isEmpty()) {
                Map<String, Object> result = buildResult("answer", aiMessage.getContentAsString());
                emitTerminalOutcome(ctx, eventEmitter, result);
                return result;
            }

            List<ToolMessage> toolMessages = invokeTools(ctx, abilityManager, validToolCalls, session, agentTag);
            completeGatedToolCalls(session, gatedResumeCallIds, validToolCalls);
            gatedResumeCallIds = Set.of();
            List<ToolMessage> releasedGated = awaitOrBackgroundRemainingGatedTools(
                    ctx, abilityManager, session, agentTag);
            if (!releasedGated.isEmpty()) {
                List<ToolMessage> merged = new ArrayList<>(toolMessages);
                merged.addAll(releasedGated);
                toolMessages = merged;
            }
            if (hostSuperseded || isCurrentHostSuperseded(session)) {
                // Remote rail afterToolCall may already have requested force-finish + U*.
                Map<String, Object> handoffFinish = tryConsumeForceFinish(ctx);
                if (handoffFinish == null) {
                    handoffFinish = forceFinishIfHostSuperseded(
                            ctx, session, toolMessages, "after_tool_handoff");
                } else {
                    Loggers.AGENT.info(
                            "Host React superseded by newer UA turn, force-finish phase=after_tool_handoff, "
                                    + "taskId={} (from tool rail)",
                            currentTaskId());
                }
                if (handoffFinish == null) {
                    handoffFinish = new HashMap<>(BackgroundDelegationHandoff.forceFinishResult());
                    handoffFinish.put("_force_finish", true);
                }
                emitTerminalOutcome(ctx, eventEmitter, handoffFinish);
                return handoffFinish;
            }
            boolean toolResultsAlreadyPersisted =
                    Boolean.TRUE.equals(ctx.getExtra().get(REACT_TOOL_RESULTS_PERSISTED));
            if (sessionUaAtomicityEnabled) {
                // Rails (e.g. navi input_required) may already have written T(+A) and set
                // REACT_TOOL_RESULTS_PERSISTED —?do not stage/flush a second TA pair.
                stagingT = toolResultsAlreadyPersisted ? null : toolMessages;
                if (stagingT != null && session != null) {
                    InFlightCompletedToolStore.putTools(session.getSessionId(), stagingT);
                }
            } else if (!toolMessages.isEmpty() && !toolResultsAlreadyPersisted) {
                addMessagesToContext(modelContext, new ArrayList<>(toolMessages), ContextWritePhase.TOOL_RESULTS);
            }
            Map<String, Object> forcedAfterTools = tryConsumeForceFinish(ctx);
            if (forcedAfterTools != null) {
                maybeCommitBackgroundProgressBeforeForceFinish(
                        ctx, modelContext, query, aiMessage, forcedAfterTools, uaPairCommitted, session);
                flushStagingTaPair(ctx, modelContext, stagingT, iteration, null);
                emitTerminalOutcome(ctx, eventEmitter, forcedAfterTools);
                return forcedAfterTools;
            }
            aiMessage = null;
        }
        flushStagingTaPair(ctx, modelContext, stagingT, iterationLimit - 1, null);
        Map<String, Object> errorResult = buildResult("error", "Max iterations reached without completion");
        emitTerminalOutcome(ctx, eventEmitter, errorResult);
        return errorResult;
    }

    protected ModelContext prepareModelContext(ContextEngine contextEngine, AgentSessionApi session, String query) {
        if (sessionUaAtomicityEnabled) {
            return prepareModelContextForInference(contextEngine, session);
        }
        return prepareModelContext(contextEngine, session, query, ContextCommitPolicy.LOOP, null);
    }

    /**
     * Creates model context with history only; current-turn user message is injected at call time.
     */
    protected ModelContext prepareModelContextForInference(ContextEngine contextEngine, AgentSessionApi session) {
        return prepareModelContext(contextEngine, session, null, ContextCommitPolicy.LOOP, null);
    }

    protected ModelContext prepareModelContext(
            ContextEngine contextEngine,
            AgentSessionApi session,
            String query,
            ContextCommitPolicy commitPolicy) {
        return prepareModelContext(contextEngine, session, query, commitPolicy, null);
    }

    protected ModelContext prepareModelContext(
            ContextEngine contextEngine,
            AgentSessionApi session,
            String query,
            ContextCommitPolicy commitPolicy,
            String contextIdOverride) {
        List<ContextEngine.ProcessorSpec> processorSpecs = resolveProcessorSpecs();
        ModelContext modelContext = contextEngine.createContext(
                contextIdOverride, session, processorSpecs, null, null);

        commitLoopContext(session, modelContext, query, commitPolicy);
        return modelContext;
    }

    private BackgroundCompletionPolicy backgroundCompletionPolicy() {
        return runtimeConfig.getBackgroundCompletionPolicy() != null
                ? runtimeConfig.getBackgroundCompletionPolicy()
                : BackgroundCompletionPolicy.DEFAULT;
    }

    private static final String DEFAULT_REMOTE_DELEGATION_PROGRESS_SYSTEM_PROMPT =
            "你是后台委派结果播报助手。用户消息中会包含某 agent 刚完成的工具返回全文。"
                    + "请只根据该工具结果，用 1–3 句中文向用户概括要点（可说明是否需补充信息）。"
                    + "禁止自我介绍，禁止说明你能调用哪些 agent，禁止重复导航对话内容，禁止调用工具。";

    private boolean isRemoteDelegationProgressRound() {
        String stage = getRemoteDelegationProgressStage();
        return stage != null && !stage.isBlank();
    }

    private boolean isTrueBackgroundCompletionRound() {
        return isBackgroundCompletionRound() && !isRemoteDelegationProgressRound();
    }

    /**
     * Background rounds use an isolated {@code background-{taskId}} buffer for LLM inference so the
     * model never sees dangling in-flight {@code A(tool_calls)} from the main ReAct loop.
     * Remote delegation progress still commits synthetic UA pairs into the shared session buffer
     * (see {@link #resolveUaCommitTarget}) so resume turns can see pending questions.
     */
    String resolveBackgroundContextIdForRound() {
        if (isBackgroundCompletionRound()) {
            return BackgroundCompletionPolicy.resolveBackgroundContextId(currentTaskId());
        }
        return null;
    }

    private int resolveIterationLimit(ReActAgentConfig config) {
        if (isTrueBackgroundCompletionRound()) {
            return backgroundCompletionPolicy().getMaxIterations();
        }
        return config.getMaxIterations();
    }

    private List<ToolInfo> resolveToolsForRound(AbilityManager abilityManager) {
        List<ToolInfo> all = abilityManager.listToolInfo();
        if (!isBackgroundCompletionRound()) {
            // ALLOW_LIST tools are U*-only (e.g. record_delegation_result); hide them on FG
            // so the model does not replay the notebook ritual and re-delegate.
            return excludeBackgroundOnlyTools(all);
        }
        if (isRemoteDelegationProgressRound()) {
            return List.of();
        }
        return backgroundCompletionPolicy().resolveTools(all);
    }

    private List<ToolInfo> excludeBackgroundOnlyTools(List<ToolInfo> all) {
        if (all == null || all.isEmpty()) {
            return List.of();
        }
        BackgroundCompletionPolicy policy = backgroundCompletionPolicy();
        if (policy.getToolExposureMode() != BackgroundCompletionPolicy.ToolExposureMode.ALLOW_LIST
                || policy.getToolAllowList().isEmpty()) {
            return all;
        }
        Set<String> backgroundOnly = policy.getToolAllowList();
        List<ToolInfo> filtered = new ArrayList<>();
        for (ToolInfo tool : all) {
            if (tool == null || tool.getName() == null) {
                continue;
            }
            if (isNameInSetIgnoreCase(tool.getName(), backgroundOnly)) {
                continue;
            }
            filtered.add(tool);
        }
        return filtered;
    }

    private static boolean isNameInSetIgnoreCase(String name, Set<String> candidates) {
        for (String candidate : candidates) {
            if (candidate != null && candidate.equalsIgnoreCase(name)) {
                return true;
            }
        }
        return false;
    }

    /**
     * Whether the originating user / synthetic U* should be injected ephemerally into this
     * model call. Applies to UA-atomicity rounds (including background-completion, which uses
     * the same deferred-U pattern). Once UA is committed, later iterations must not re-append
     * the same U after tool results.
     */
    private boolean shouldDeferUserQuery(boolean uaPairCommitted) {
        return sessionUaAtomicityEnabled && !uaPairCommitted;
    }

    private void commitBackgroundUaPairIfEnabled(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            String query,
            AssistantMessage assistantToPersist) {
        UaCommitHelper.commitBackgroundCompletionUaPair(
                resolveUaCommitTarget(ctx, modelContext),
                query,
                assistantToPersist,
                currentTaskId(),
                modelContext.sessionId());
    }

    /**
     * Remote progress speak rounds infer on an isolated buffer but must persist synthetic UA pairs
     * into the shared session buffer for resume.
     */
    private ModelContext resolveUaCommitTarget(AgentCallbackContext ctx, ModelContext modelContext) {
        if (!isRemoteDelegationProgressRound()) {
            return modelContext;
        }
        ContextEngine contextEngine = resolveContextEngine(ctx);
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        if (contextEngine == null || session == null) {
            return modelContext;
        }
        ModelContext shared = contextEngine.getContext(null, session.getSessionId());
        return shared != null ? shared : modelContext;
    }

    private void commitBackgroundTaPairIfEnabled(
            ModelContext modelContext,
            List<ToolMessage> stagingT,
            AssistantMessage assistantToPersist,
            int round) {
        UaCommitHelper.commitBackgroundCompletionTaPair(
                modelContext,
                stagingT,
                assistantToPersist,
                currentTaskId(),
                round);
    }

    protected void commitLoopContext(AgentSessionApi session, ModelContext modelContext, String query) {
        commitLoopContext(session, modelContext, query, ContextCommitPolicy.LOOP);
    }

    private void commitLoopContext(
            AgentSessionApi session,
            ModelContext modelContext,
            String query,
            ContextCommitPolicy commitPolicy) {
        if (!commitPolicy.shouldPersist()) {
            return;
        }

        if (!isBackgroundCompletionRound() && !hasPersistedContext(modelContext)) {
            List<BaseMessage> staticHistory = resolveHistoryMessages();
            if (staticHistory != null && !staticHistory.isEmpty()) {
                addMessagesToContext(modelContext, staticHistory, ContextWritePhase.INITIAL);
            }
            SessionHistoryLoader loader = runtimeConfig.getSessionHistoryLoader();
            if (loader != null) {
                String agentId = runtimeConfig.getAgentId();
                List<BaseMessage> loadedHistoryMessages = loader.load(agentId, session.getSessionId());
                if (loadedHistoryMessages != null && !loadedHistoryMessages.isEmpty()) {
                    addMessagesToContext(
                            modelContext, loadedHistoryMessages, ContextWritePhase.INITIAL);
                }
            }
        }

        if (query != null && !query.isBlank() && !sessionUaAtomicityEnabled) {
            BaseMessage userMessage = isBackgroundCompletionRound()
                    ? MessageStamper.stampBackgroundCompletionUser(query, currentTaskId())
                    : new UserMessage(query);
            addMessagesToContext(
                    modelContext, List.of(userMessage), ContextWritePhase.INITIAL);
        }
    }

    private void flushStagingTaPair(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            List<ToolMessage> stagingT,
            int round,
            AssistantMessage modelAssistant) {
        if (!sessionUaAtomicityEnabled || stagingT == null || stagingT.isEmpty()) {
            return;
        }
        AssistantMessage closing = resolveTaClosingAssistant(ctx, modelAssistant);
        if (isBackgroundCompletionRound()) {
            commitBackgroundTaPairIfEnabled(modelContext, stagingT, closing, round);
            return;
        }
        UaCommitHelper.commitTaPair(
                modelContext,
                stagingT,
                closing,
                currentTaskId(),
                round);
        if (ctx != null && ctx.getSession() instanceof AgentSessionApi agentSession) {
            String sessionId = agentSession.getSessionId();
            for (ToolMessage toolMessage : stagingT) {
                if (toolMessage != null && toolMessage.getToolCallId() != null) {
                    InFlightCompletedToolStore.removeTool(sessionId, toolMessage.getToolCallId());
                }
            }
            InFlightCompletedToolStore.clearHost(sessionId, currentTaskId());
        }
    }

    private static AssistantMessage resolveTaClosingAssistant(
            AgentCallbackContext ctx, AssistantMessage modelAssistant) {
        if (modelAssistant != null) {
            String text = modelAssistant.getContentAsString();
            if (text != null && !text.isBlank()) {
                return AssistantMessage.builder().content(text).build();
            }
        }
        if (ctx != null && ctx.getExtra() != null) {
            Object override = ctx.getExtra().get(FORCE_FINISH_TA_ASSISTANT);
            if (override != null && !String.valueOf(override).isBlank()) {
                return AssistantMessage.builder().content(String.valueOf(override).trim()).build();
            }
        }
        return AssistantMessage.builder().content("").build();
    }

    protected void addMessagesToContext(
            ModelContext modelContext,
            List<BaseMessage> messages,
            ContextWritePhase phase) {
        addMessagesToContext(modelContext, messages, phase, ContextCommitPolicy.LOOP);
    }

    protected void addMessagesToContext(
            ModelContext modelContext,
            List<BaseMessage> messages,
            ContextWritePhase phase,
            ContextCommitPolicy commitPolicy) {
        if (!commitPolicy.shouldPersist()) {
            return;
        }
        String taskId = currentTaskId();
        int round = stampRoundForPhase(phase);
        modelContext.addMessages(MessageStamper.stamp(messages, taskId, round));
    }

    private static AgentCallbackContext buildCallbackContext(
            BaseAgent agentOwner,
            ReActAgentConfig config,
            AgentSessionApi session,
            ModelContext modelContext) {
        AgentCallbackContext ctx = AgentCallbackContext.builder()
                .agent(agentOwner)
                .config(config)
                .session(session)
                .context(modelContext)
                .build();
        String taskId = currentTaskId();
        if (taskId != null && !taskId.isBlank()) {
            Map<String, Object> extra = new HashMap<>();
            extra.put(MessageStamper.TASK_REF_KEY, taskId);
            ctx.setExtra(extra);
        }
        return ctx;
    }

    private static String currentTaskId() {
        return ReactRoundContext.currentTaskId();
    }

    private static int currentUaTurnSeq() {
        return ReactRoundContext.currentUaTurnSeq();
    }

    /** Host react task id for delegation rails (alias for {@link #currentTaskId()}). */
    public static String currentHostTaskId() {
        return currentTaskId();
    }

    /** Host UA turn sequence for delegation rails (alias for {@link #currentUaTurnSeq()}). */
    public static int currentHostUaTurnSeq() {
        return currentUaTurnSeq();
    }

    private static int stampRoundForPhase(ContextWritePhase phase) {
        if (phase != ContextWritePhase.ASSISTANT && phase != ContextWritePhase.TOOL_RESULTS) {
            return -1;
        }
        Integer round = ReactRoundContext.stampRoundOrNull();
        return round != null ? round : -1;
    }

    private static void setStampRound(int iteration) {
        ReactRoundContext.setStampRound(iteration);
    }

    protected List<ContextEngine.ProcessorSpec> resolveProcessorSpecs() {
        List<ContextEngine.ProcessorSpec> fromRuntime = runtimeConfig.getContextProcessors();
        if (fromRuntime != null && !fromRuntime.isEmpty()) {
            return fromRuntime;
        }
        List<Object> fromConfig = runtimeConfig.getReactConfig().getContextProcessors();
        if (fromConfig == null || fromConfig.isEmpty()) {
            return null;
        }
        List<ContextEngine.ProcessorSpec> specs = new ArrayList<>();
        for (Object proc : fromConfig) {
            if (proc instanceof ContextEngine.ProcessorSpec spec) {
                specs.add(spec);
            }
        }
        return specs.isEmpty() ? null : specs;
    }

    protected List<BaseMessage> resolveHistoryMessages() {
        List<BaseMessage> history = runtimeConfig.getHistoryMessages();
        return history != null && !history.isEmpty() ? history : null;
    }

    protected List<BaseMessage> buildSystemMessages() {
        if (isRemoteDelegationProgressRound()) {
            String prompt = runtimeConfig.getRemoteDelegationProgressSystemPrompt();
            if (prompt == null || prompt.isBlank()) {
                prompt = DEFAULT_REMOTE_DELEGATION_PROGRESS_SYSTEM_PROMPT;
            }
            return List.of(new SystemMessage(prompt));
        }
        if (isTrueBackgroundCompletionRound()) {
            String prompt = runtimeConfig.getBackgroundCompletionSystemPrompt();
            if (prompt == null || prompt.isBlank()) {
                return List.of();
            }
            return List.of(new SystemMessage(prompt));
        }
        String systemPrompt = runtimeConfig.getSystemPrompt();
        if (systemPrompt == null || systemPrompt.isBlank()) {
            return List.of();
        }
        return List.of(new SystemMessage(systemPrompt));
    }

    private static boolean hasPersistedContext(ModelContext modelContext) {
        return modelContext != null && !modelContext.getMessages().isEmpty();
    }

    private AssistantMessage railedCallModel(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            List<ToolInfo> tools,
            ReActAgentConfig config,
            AgentSessionApi session,
            AgentStreamEventEmitter eventEmitter,
            RemoteToolStreamTracker streamTracker,
            String deferredQuery,
            List<ToolMessage> stagingT,
            int taCommitRound) throws Exception {

        prepareModelCallInputs(ctx, modelContext, tools, deferredQuery);
        finalizeModelCallInputs(ctx, modelContext, deferredQuery, stagingT, taCommitRound);
        RailExecutor.execute(
                ctx,
                AgentCallbackEvent.BEFORE_MODEL_CALL,
                AgentCallbackEvent.AFTER_MODEL_CALL,
                AgentCallbackEvent.ON_MODEL_EXCEPTION,
                () -> {
                    if (ctx.hasForceFinishRequest()) {
                        return null;
                    }
                    AssistantMessage response = invokeModelBody(
                            modelContext, tools, config, session, eventEmitter, streamTracker, ctx);
                    if (ctx.getInputs() instanceof ModelCallInputs inputs) {
                        inputs.setResponse(response);
                    }
                    return response;
                });
        return readModelCallResponse(ctx);
    }

    private static AssistantMessage readModelCallResponse(AgentCallbackContext ctx) {
        if (ctx.getInputs() instanceof ModelCallInputs inputs) {
            Object response = inputs.getResponse();
            if (response instanceof AssistantMessage assistantMessage) {
                return assistantMessage;
            }
        }
        return null;
    }

    private static void prepareModelCallInputs(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            List<ToolInfo> tools,
            List<Object> previewMessages) {
        ctx.setInputs(ModelCallInputs.builder()
                .messages(previewMessages != null ? new ArrayList<>(previewMessages) : new ArrayList<>())
                .tools(tools != null ? new ArrayList<>(tools) : null)
                .build());
    }

    private void prepareModelCallInputs(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            List<ToolInfo> tools,
            String deferredQuery) {
        prepareModelCallInputs(
                ctx,
                modelContext,
                tools,
                buildPreviewMessages(modelContext, deferredQuery, ctx));
    }

    protected List<Object> buildPreviewMessages(
            ModelContext modelContext,
            String deferredQuery,
            AgentCallbackContext ctx) {
        List<Object> previewMessages = new ArrayList<>();
        for (BaseMessage message : buildSystemMessages()) {
            previewMessages.add(message);
        }
        for (BaseMessage message : modelContext.getMessages()) {
            previewMessages.add(message);
        }
        if (deferredQuery != null && !deferredQuery.isBlank()) {
            previewMessages.add(buildDeferredUserMessage(deferredQuery));
        }
        return previewMessages;
    }

    protected List<Object> buildPreviewMessages(ModelContext modelContext, String deferredQuery) {
        return buildPreviewMessages(modelContext, deferredQuery, null);
    }

    public static ContextEngine resolveContextEngine(AgentCallbackContext ctx) {
        return ReactRoundContext.resolveContextEngine(ctx);
    }

    private UserMessage buildDeferredUserMessage(String deferredQuery) {
        String taskId = currentTaskId();
        UserMessage user;
        if (isBackgroundCompletionRound()) {
            user = MessageStamper.stampBackgroundCompletionUser(deferredQuery, taskId);
        } else {
            int uaTurnSeq = currentUaTurnSeq();
            user = uaTurnSeq >= 0
                    ? MessageStamper.stampUser(deferredQuery, taskId, uaTurnSeq)
                    : MessageStamper.stampUser(deferredQuery, taskId, -1);
        }
        return MessageStamper.markModelCallEphemeral(user);
    }

    private void finalizeModelCallInputs(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            String deferredQuery,
            List<ToolMessage> stagingT,
            int taCommitRound) {
        if (!(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        List<ToolInfo> tools = inputs.getTools();
        ContextWindow window = modelContext.getContextWindow(
                buildSystemMessages(),
                tools != null && !tools.isEmpty() ? tools : null,
                null,
                null);
        List<Object> messages = new ArrayList<>(window.getMessages());
        if (sessionUaAtomicityEnabled && stagingT != null && !stagingT.isEmpty()) {
            messages.addAll(MessageStamper.markModelCallEphemeral(
                    MessageStamper.stamp(new ArrayList<>(stagingT), currentTaskId(), taCommitRound)));
        }
        if (deferredQuery != null && !deferredQuery.isBlank()) {
            messages.add(buildDeferredUserMessage(deferredQuery));
        }
        inputs.setMessages(messages);
        inputs.setTools(window.getToolList() != null && !window.getToolList().isEmpty()
                ? window.getToolList()
                : null);
    }

    private Map<String, Object> completePendingModelWithAfterRail(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            List<ToolInfo> tools,
            AssistantMessage response,
            int iteration,
            String deferredQuery,
            List<ToolMessage> stagingT) {
        stampModelCallIteration(ctx, iteration + 1);
        prepareModelCallInputs(ctx, modelContext, tools, deferredQuery);
        finalizeModelCallInputs(ctx, modelContext, deferredQuery, stagingT, iteration);
        // Attach pending response before rails so AFTER_MODEL_CALL can observe toolCalls.
        // BEFORE_MODEL_CALL still logs context-window INPUT (may omit the pending UA pair).
        if (ctx.getInputs() instanceof ModelCallInputs inputs) {
            inputs.setResponse(response);
        }
        ctx.fire(AgentCallbackEvent.BEFORE_MODEL_CALL);
        ctx.fire(AgentCallbackEvent.AFTER_MODEL_CALL);
        return tryConsumeForceFinish(ctx);
    }

    /**
     * Resume path for SA-approved gated toolCalls: skip LLM and rebuild the same callIds from
     * {@link GatedToolCallRegistry}.
     */
    private static AssistantMessage tryPrepareGatedToolResume(AgentSessionApi session, String query) {
        if (session == null || !GatedToolCallKeys.isResumeQuery(query)) {
            return null;
        }
        List<GatedToolCall> gated = GatedToolCallRegistry.list(session);
        if (gated.isEmpty()) {
            Loggers.AGENT.warning("Gated tool resume query but no parked calls sessionId={}",
                    session.getSessionId());
            return null;
        }
        List<ToolCall> toolCalls = new ArrayList<>();
        for (GatedToolCall entry : gated) {
            if (entry == null || entry.getCallId() == null) {
                continue;
            }
            if (entry.isResumable()) {
                GatedToolCallRegistry.approve(session, entry.getCallId());
            }
            GatedToolCall approved = GatedToolCallRegistry.get(session, entry.getCallId());
            if (approved == null || !approved.isApproved()) {
                continue;
            }
            toolCalls.add(ToolCall.builder()
                    .id(approved.getCallId())
                    .type("function")
                    .name(approved.getToolName())
                    .arguments(approved.getArgumentsJson() != null ? approved.getArgumentsJson() : "{}")
                    .build());
        }
        if (toolCalls.isEmpty()) {
            return null;
        }
        return AssistantMessage.builder()
                .content("")
                .toolCalls(toolCalls)
                .build();
    }

    /**
     * Prefer the human query stored at park time so UA / later LLM iters never see
     * {@link GatedToolCallKeys#RESUME_QUERY}.
     */
    private static String resolveGatedResumeUserQuery(AgentSessionApi session, String resumeQuery) {
        if (session == null) {
            return null;
        }
        for (GatedToolCall entry : GatedToolCallRegistry.list(session)) {
            if (entry == null) {
                continue;
            }
            String original = entry.getOriginalUserQuery();
            if (original != null && !original.isBlank() && !GatedToolCallKeys.isResumeQuery(original)) {
                return original.trim();
            }
        }
        // Fall back: strip a leading resume token if SA sent "__GATED_TOOL_APPROVE__\\n导航去陆家嘴".
        if (resumeQuery != null && resumeQuery.contains(GatedToolCallKeys.RESUME_QUERY)) {
            String stripped = resumeQuery.replace(GatedToolCallKeys.RESUME_QUERY, "").trim();
            if (!stripped.isBlank()) {
                return stripped;
            }
        }
        return null;
    }

    private static Set<String> toolCallIdsOf(AssistantMessage assistant) {
        if (assistant == null || assistant.getToolCalls() == null || assistant.getToolCalls().isEmpty()) {
            return Set.of();
        }
        Set<String> ids = new LinkedHashSet<>();
        for (ToolCall toolCall : assistant.getToolCalls()) {
            if (toolCall != null && toolCall.getId() != null && !toolCall.getId().isBlank()) {
                ids.add(toolCall.getId());
            }
        }
        return Set.copyOf(ids);
    }

    private static void completeGatedToolCalls(
            AgentSessionApi session, Set<String> gatedResumeCallIds, List<ToolCall> executed) {
        if (session == null) {
            return;
        }
        if (gatedResumeCallIds != null) {
            for (String callId : gatedResumeCallIds) {
                GatedToolCallRegistry.complete(session, callId);
            }
        }
        if (executed == null) {
            return;
        }
        for (ToolCall toolCall : executed) {
            if (toolCall != null && toolCall.getId() != null
                    && GatedToolCallRegistry.isGated(session, toolCall.getId())) {
                GatedToolCallRegistry.complete(session, toolCall.getId());
            }
        }
    }

    /**
     * After a tool round that left some callIds WAITING (partial cross-DA park): wait briefly for
     * SA sticky resume to complete them (WAITING list empties). On timeout, mark remaining
     * BACKGROUND so ReactLoop continues; same callId stays resumable for a later
     * {@code __GATED_TOOL_APPROVE__}.
     */
    private List<ToolMessage> awaitOrBackgroundRemainingGatedTools(
            AgentCallbackContext ctx,
            AbilityManager abilityManager,
            AgentSessionApi session,
            String agentTag) {
        if (session == null || isBackgroundCompletionRound()) {
            return List.of();
        }
        String hostTaskId = currentTaskId();
        if (hostTaskId == null || hostTaskId.isBlank()) {
            return List.of();
        }
        if (GatedToolCallRegistry.listWaitingForHost(session, hostTaskId).isEmpty()) {
            return List.of();
        }
        long timeoutMs = GatedToolCallKeys.resolveReleaseTimeoutMs();
        long deadline = System.currentTimeMillis() + timeoutMs;
        Loggers.AGENT.info(
                "Awaiting SA gate release for parked tools up to {}ms hostTaskId={}",
                timeoutMs,
                hostTaskId);
        while (true) {
            List<GatedToolCall> waiting = GatedToolCallRegistry.listWaitingForHost(session, hostTaskId);
            if (waiting.isEmpty()) {
                Loggers.AGENT.info(
                        "Gated WAITING tools cleared (SA resume or complete) hostTaskId={}",
                        hostTaskId);
                return List.of();
            }
            // SA sticky may have approved; execute those callIds on this host before next LLM.
            List<GatedToolCall> approved = GatedToolCallRegistry.listApprovedForHost(session, hostTaskId);
            if (!approved.isEmpty()) {
                List<ToolCall> toRun = new ArrayList<>();
                Set<String> ids = new LinkedHashSet<>();
                for (GatedToolCall entry : approved) {
                    // Skip if a parallel sticky resume already completed this callId.
                    GatedToolCall live = GatedToolCallRegistry.get(session, entry.getCallId());
                    if (live == null || !live.isApproved()) {
                        continue;
                    }
                    toRun.add(ToolCall.builder()
                            .id(entry.getCallId())
                            .type("function")
                            .name(entry.getToolName())
                            .arguments(entry.getArgumentsJson() != null ? entry.getArgumentsJson() : "{}")
                            .build());
                    ids.add(entry.getCallId());
                }
                if (!toRun.isEmpty()) {
                    Loggers.AGENT.info(
                            "Executing SA-approved gated tools on host callIds={}",
                            ids);
                    List<ToolMessage> more = invokeTools(ctx, abilityManager, toRun, session, agentTag);
                    completeGatedToolCalls(session, ids, toRun);
                    return more;
                }
            }
            if (System.currentTimeMillis() >= deadline) {
                for (GatedToolCall entry : waiting) {
                    GatedToolCallRegistry.markBackground(session, entry.getCallId());
                    Loggers.AGENT.info(
                            "Gated tool await timed out; marking BACKGROUND callId={}, toolName={}",
                            entry.getCallId(),
                            entry.getToolName());
                }
                return List.of();
            }
            try {
                Thread.sleep(50L);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                for (GatedToolCall entry : GatedToolCallRegistry.listWaitingForHost(session, hostTaskId)) {
                    GatedToolCallRegistry.markBackground(session, entry.getCallId());
                }
                return List.of();
            }
        }
    }

    private static Map<String, Object> tryConsumeForceFinish(AgentCallbackContext ctx) {
        if (ctx == null || !ctx.hasForceFinishRequest()) {
            return null;
        }
        return ctx.consumeForceFinish().getResult();
    }

    /**
     * Emit {@code [LLM-OUTPUT]} for the assistant decision of this iteration.
     * Must run before any AFTER_MODEL force-finish return so HTML / first-class
     * parsers still see {@code A:} when rails suspend with {@code input_required}.
     */
    private static void logLlmOutput(
            AgentSessionApi session,
            int iterationOneBased,
            boolean fromPendingReplay,
            AssistantMessage aiMessage,
            List<ToolCall> validToolCalls) {
        logLlmOutput(session, iterationOneBased, fromPendingReplay, aiMessage, validToolCalls, null);
    }

    private static void logLlmOutput(
            AgentSessionApi session,
            int iterationOneBased,
            boolean fromPendingReplay,
            AssistantMessage aiMessage,
            List<ToolCall> validToolCalls,
            AgentCallbackContext ctx) {
        if (aiMessage == null) {
            return;
        }
        String modelCallId = "";
        if (ctx != null && ctx.getExtra() != null) {
            Object id = ctx.getExtra().get("model_call_id");
            if (id != null) {
                modelCallId = String.valueOf(id);
            }
        }
        Loggers.LLM.info(
                "[LLM-OUTPUT] sessionId={}, iteration={}, model_call_id={}, from_pending={}, replay={}, content={}, toolCalls={}",
                session != null ? session.getSessionId() : null,
                iterationOneBased,
                modelCallId,
                fromPendingReplay,
                fromPendingReplay,
                preview(aiMessage.getContentAsString()),
                formatToolCalls(validToolCalls));
    }

    /**
     * When a newer user turn committed placeholders for this host React task, stop the loop
     * without writing more default-buffer T/A. Late tool results in {@code stagingT} are published
     * as background U* (with real payload) then force-finished for A2A.
     */
    private Map<String, Object> forceFinishIfHostSuperseded(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            List<ToolMessage> stagingT,
            String phase) {
        String hostTaskId = currentTaskId();
        if (session == null || hostTaskId == null || hostTaskId.isBlank()) {
            return null;
        }
        if (!SupersededHostTaskStore.isHostSuperseded(session, hostTaskId)) {
            return null;
        }
        // Parked gated toolCalls on this host must keep the React loop for same-callId resume.
        if (GatedToolCallRegistry.hasWaitingForHost(session, hostTaskId)) {
            return null;
        }
        Map<String, Object> finish = publishStagingAsBackgroundCompletion(ctx, session, stagingT);
        if (finish == null) {
            finish = tryConsumeForceFinish(ctx);
        }
        if (finish == null) {
            finish = new HashMap<>(BackgroundDelegationHandoff.forceFinishResult());
            finish.put("_force_finish", true);
        }
        Loggers.AGENT.info(
                "Host React superseded by newer UA turn, force-finish phase={}, taskId={}",
                phase,
                hostTaskId);
        return finish;
    }

    private static boolean isCurrentHostSuperseded(AgentSessionApi session) {
        String hostTaskId = currentTaskId();
        return session != null
                && hostTaskId != null
                && !hostTaskId.isBlank()
                && SupersededHostTaskStore.isHostSuperseded(session, hostTaskId);
    }

    /**
     * Publish real results held in staging for abandoned call ids as U*, then return a
     * non-settling A2A handoff. Mid-flight tool bodies (e.g. {@code search_poi}) must not
     * complete the A2A task —?U*d {@code notify_sa_msg} settles later with the user-facing body.
     * Staging is not written to the shared default buffer.
     */
    private Map<String, Object> publishStagingAsBackgroundCompletion(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            List<ToolMessage> stagingT) {
        if (stagingT == null || stagingT.isEmpty()) {
            return null;
        }
        Map<String, Object> lastFinish = null;
        for (ToolMessage toolMessage : stagingT) {
            if (toolMessage == null || toolMessage.getToolCallId() == null) {
                continue;
            }
            String callId = toolMessage.getToolCallId();
            if (!SupersededHostTaskStore.isAbandonedCall(session, callId)
                    && !InFlightDelegationRegistry.hadPlaceholder(session, callId)) {
                continue;
            }
            String toolName = resolveToolNameForCall(session, callId, toolMessage);
            String output = toolMessage.getContentAsString();
            Map<String, Object> normalized = new HashMap<>();
            normalized.put("result_type", "answer");
            normalized.put("output", output != null ? output : "");

            var existing = InFlightDelegationRegistry.get(session, callId);
            String userQuery = existing != null ? existing.getUserQuery() : null;
            String a2aTaskId = resolveDeferredA2aTaskId(session);
            if (a2aTaskId != null && !a2aTaskId.isBlank()) {
                DeferredA2aHandoffSettle.register(a2aTaskId);
            }
            BackgroundDelegationCompletionPayload payload = BackgroundDelegationCompletionPayload.builder()
                    .callId(callId)
                    .toolName(toolName)
                    .userQuery(userQuery)
                    .hostTaskId(currentTaskId())
                    .a2aTaskId(a2aTaskId)
                    .toolResult(normalized)
                    .resultType("answer")
                    .hadPlaceholder(true)
                    .build();
            BackgroundDelegationEventPublisher.publish(ctx != null ? ctx.getAgent() : null, session, payload);
            InFlightDelegationRegistry.complete(session, callId);
            // Encode tool body only for U*d query text —?never as A2A terminal answer.
            lastFinish = backgroundStagingHandoffFinish();
            Loggers.AGENT.info(
                    "Published staging U*d with A2A handoff pending settle callId={}, toolName={}, a2aTaskId={}",
                    callId,
                    toolName,
                    a2aTaskId);
        }
        return lastFinish;
    }

    /**
     * Force-finish after publishing a mid-flight local tool as U*d. Non-settling so the A2A
     * task stays open until U*d {@code notify_sa_msg} (or MCP progress) settles.
     */
    static Map<String, Object> backgroundStagingHandoffFinish() {
        Map<String, Object> finish = new HashMap<>(BackgroundDelegationHandoff.forceFinishResult());
        finish.put("_force_finish", true);
        return finish;
    }

    /** Same resolution as {@link com.openjiuwen.core.duplexagent.delegation.InFlightLocalToolInterruptRail}. */
    private static String resolveDeferredA2aTaskId(AgentSessionApi session) {
        String hostTaskId = currentTaskId();
        if (session != null && hostTaskId != null && !hostTaskId.isBlank()) {
            Object raw = session.getState(InFlightDelegationKeys.STATE_HOST_A2A_TASK_MAP);
            if (raw instanceof Map<?, ?> map) {
                Object value = map.get(hostTaskId);
                if (value != null && !String.valueOf(value).isBlank()) {
                    return String.valueOf(value);
                }
            }
        }
        return DeferredA2aHandoffSettle.currentA2aTaskId();
    }

    private static String resolveToolNameForCall(
            AgentSessionApi session, String callId, ToolMessage toolMessage) {
        var existing = InFlightDelegationRegistry.get(session, callId);
        if (existing != null && existing.getToolName() != null && !existing.getToolName().isBlank()) {
            return existing.getToolName();
        }
        if (toolMessage.getMetadata() != null) {
            Object name = toolMessage.getMetadata().get(InFlightDelegationKeys.METADATA_TOOL_NAME);
            if (name != null && !String.valueOf(name).isBlank()) {
                return String.valueOf(name);
            }
        }
        return "tool";
    }

    /**
     * Background remote-progress rounds force-finish before the normal UA commit point; persist
     * synthetic U+A ({@code working}/{@code cancelled}/{@code input_required}/{@code completed})
     * so later resume turns can see delegation progress.
     */
    private void maybeCommitBackgroundProgressBeforeForceFinish(
            AgentCallbackContext ctx,
            ModelContext modelContext,
            String query,
            AssistantMessage aiMessage,
            Map<String, Object> forced,
            boolean uaPairCommitted,
            AgentSessionApi session) {
        if (forced == null
                || uaPairCommitted
                || (!sessionUaAtomicityEnabled && !isBackgroundCompletionRound())
                || !isBackgroundCompletionRound()
                || query == null
                || query.isBlank()) {
            return;
        }
        if (getRemoteDelegationProgressStage() == null
                && !RemoteDelegationProgressPayload.isRemoteDelegationProgressQuery(query)
                && !McpAsyncTaskProgressPayload.isMcpAsyncTaskProgressQuery(query)) {
            return;
        }
        UaCommitHelper.commitBackgroundCompletionUaPair(
                resolveUaCommitTarget(ctx, modelContext),
                query,
                resolveForceFinishAssistant(ctx, aiMessage, forced),
                currentTaskId(),
                session != null ? session.getSessionId() : null);
    }

    private static AssistantMessage resolveForceFinishAssistant(
            AgentCallbackContext ctx,
            AssistantMessage aiMessage,
            Map<String, Object> forced) {
        if (aiMessage != null) {
            String text = aiMessage.getContentAsString();
            if (text != null && !text.isBlank()) {
                return AssistantMessage.builder().content(text).build();
            }
        }
        if (ctx != null && ctx.getExtra() != null) {
            Object override = ctx.getExtra().get(FORCE_FINISH_TA_ASSISTANT);
            if (override != null && !String.valueOf(override).isBlank()) {
                return AssistantMessage.builder().content(String.valueOf(override).trim()).build();
            }
        }
        if (forced != null) {
            Object output = forced.get("output");
            if (output != null && !String.valueOf(output).isBlank()) {
                return AssistantMessage.builder().content(String.valueOf(output)).build();
            }
        }
        return AssistantMessage.builder().content("").build();
    }

    /**
     * Mirrors {@code ReActAgent.invoke}: fires {@link AgentCallbackEvent#BEFORE_INVOKE} so rails
     * (e.g. MCP input resume) can short-circuit the loop before the first model call.
     */
    private static Map<String, Object> fireBeforeInvoke(
            BaseAgent agentOwner,
            AgentCallbackContext ctx,
            String query,
            Map<String, Object> inputs) {
        if (agentOwner == null || query == null || query.isBlank()) {
            return null;
        }
        Object queryPayload = inputs != null ? inputs.getOrDefault("query", query) : query;
        ctx.setInputs(InvokeInputs.builder()
                .query(query)
                .queryPayload(queryPayload)
                .build());
        agentOwner.fireCallbackEvent(AgentCallbackEvent.BEFORE_INVOKE, ctx);
        return tryConsumeForceFinish(ctx);
    }

    /**
     * Unrailed, non-streaming model invoke for speculative {@link #invokePlanModelOnly}.
     */
    protected AssistantMessage callModelSpeculative(
            ModelContext modelContext,
            String query,
            List<ToolInfo> tools,
            ReActAgentConfig config) throws Exception {
        List<Object> messages = buildPreviewMessages(modelContext, query);
        List<ToolInfo> toolList = tools != null && !tools.isEmpty() ? tools : null;
        return resolveModel().invoke(
                messages,
                toolList,
                null,
                null,
                config.getModelName(),
                null,
                null,
                null,
                null,
                Map.of());
    }

    protected AssistantMessage invokeModelBody(
            ModelContext modelContext,
            List<ToolInfo> tools,
            ReActAgentConfig config,
            AgentSessionApi session,
            AgentStreamEventEmitter eventEmitter,
            RemoteToolStreamTracker streamTracker,
            AgentCallbackContext ctx) throws Exception {

        List<Object> messages;
        List<ToolInfo> toolList;
        if (ctx != null && ctx.getInputs() instanceof ModelCallInputs inputs
                && inputs.getMessages() != null && !inputs.getMessages().isEmpty()) {
            messages = new ArrayList<>(inputs.getMessages());
            toolList = inputs.getTools() != null && !inputs.getTools().isEmpty()
                    ? inputs.getTools()
                    : null;
        } else {
            List<BaseMessage> systemMessages = buildSystemMessages();
            ContextWindow window = modelContext.getContextWindow(
                    systemMessages,
                    tools != null && !tools.isEmpty() ? tools : null,
                    null,
                    null);
            messages = new ArrayList<>(window.getMessages());
            toolList = window.getToolList() != null && !window.getToolList().isEmpty()
                    ? window.getToolList()
                    : null;
        }

        if (!shouldStreamModel(session)) {
            return resolveModel().invoke(
                    messages,
                    toolList,
                    null,
                    null,
                    config.getModelName(),
                    null,
                    null,
                    null,
                    null,
                    Map.of());
        }

        BackgroundCompletionAsyncEventEmitter asyncEmitter = resolveBackgroundAsyncEventEmitter(ctx);
        if (eventEmitter != null) {
            eventEmitter.modelCallStart();
        }
        if (asyncEmitter != null) {
            asyncEmitter.modelCallStart();
        }

        int[] chunkIndexRef = {0};
        Iterator<AssistantMessageChunk> chunks = resolveModel().stream(
                messages,
                toolList,
                null,
                null,
                config.getModelName(),
                null,
                null,
                null,
                null,
                Map.of());

        AssistantMessageChunk mergedChunk = null;
        while (chunks.hasNext()) {
            AssistantMessageChunk chunk = chunks.next();
            if (chunk == null) {
                continue;
            }
            mergedChunk = mergedChunk == null ? chunk : mergedChunk.merge(chunk);
            writeStreamChunk(session, chunkIndexRef, chunk, eventEmitter, asyncEmitter, streamTracker);
        }

        AssistantMessageChunk finalChunk = mergedChunk != null
                ? mergedChunk
                : AssistantMessageChunk.builder().build();
        if (eventEmitter != null) {
            eventEmitter.modelCallEnd(buildUsagePayload(finalChunk));
        }
        if (asyncEmitter != null) {
            asyncEmitter.modelCallEnd(buildUsagePayload(finalChunk));
        }

        return AssistantMessage.builder()
                .content(finalChunk.getContent())
                .toolCalls(finalChunk.getToolCalls())
                .usageMetadata(finalChunk.getUsageMetadata())
                .finishReason(finalChunk.getFinishReason())
                .parserContent(finalChunk.getParserContent())
                .reasoningContent(finalChunk.getReasoningContent())
                .build();
    }

    /**
     * Navi/finance A2A agents already receive {@link com.openjiuwen.core.session.stream.StreamMode#OUTPUT}
     * from {@code Runner.runAgentStreaming}; that is enough for {@code model.stream()}.
     *
     * <p>Do not call {@link AgentStreamSessionSupport#prepareStreamingSession} here —?enabling
     * agent-events on remote agents leaks {@code AgentStreamEvent} strings into A2A artifacts and
     * can race stream teardown before {@code input_required} is emitted.
     */
    private void prepareLlmStreamingSession(AgentSessionApi session) {
        if (session == null || !runtimeConfig.isLlmStreaming()) {
            return;
        }
        AgentStreamSessionSupport.ensureStreamModes(session, List.of(StreamMode.OUTPUT));
    }

    private boolean shouldStreamModel(AgentSessionApi session) {
        return AgentStreamSessionSupport.hasOutputStream(session)
                || AgentStreamSessionSupport.hasAgentEvents(session);
    }

    private static void writeStreamChunk(
            AgentSessionApi session,
            int[] chunkIndexRef,
            AssistantMessageChunk chunk,
            AgentStreamEventEmitter eventEmitter,
            BackgroundCompletionAsyncEventEmitter asyncEmitter,
            RemoteToolStreamTracker streamTracker) {
        if (chunk == null) {
            return;
        }
        String chunkText = normalizeChunkText(chunk.getContentAsString());
        if (chunkText.isEmpty()) {
            return;
        }
        String delta = streamTracker == null
                ? chunkText
                : streamTracker.toIncrementalDelta("llm-output", chunkText);
        if (delta.isBlank()) {
            return;
        }
        if (session != null) {
            String hostTaskId = currentTaskId();
            if (hostTaskId != null && !hostTaskId.isBlank()) {
                InFlightCompletedToolStore.appendPartialAssistant(
                        session.getSessionId(), hostTaskId, delta);
            }
        }
        if (eventEmitter != null) {
            eventEmitter.textDelta(delta);
        }
        if (asyncEmitter != null) {
            asyncEmitter.textDelta(delta);
        }
        if (AgentStreamSessionSupport.hasOutputStream(session)) {
            session.updateState(Map.of(REACT_LLM_OUTPUT_STREAMED, true));
            session.writeStream(new OutputSchema("llm_output", chunkIndexRef[0]++, Map.of(
                    "content", delta,
                    "result_type", "answer")));
        }
    }

    private static Map<String, Object> buildUsagePayload(AssistantMessageChunk chunk) {
        if (chunk == null || chunk.getUsageMetadata() == null) {
            return Map.of();
        }
        return Map.of("usage_metadata", chunk.getUsageMetadata());
    }

    private static String normalizeChunkText(String text) {
        return text == null ? "" : text;
    }

    private void registerStreamEventEmitter(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            AbilityManager abilityManager) {
        AgentStreamEventEmitter eventEmitter = AgentStreamEventEmitter.maybeCreate(session);
        BackgroundCompletionAsyncEventEmitter asyncEmitter = null;
        if (isBackgroundCompletionRound()
                && backgroundCompletionPolicy().getResultDelivery()
                        == BackgroundCompletionPolicy.ResultDelivery.ASYNC_AGENT_EVENTS) {
            asyncEmitter = BackgroundCompletionAsyncEventEmitter.create(
                    session,
                    resolveAsyncTaskSink(abilityManager));
        }
        if (eventEmitter == null && asyncEmitter == null) {
            return;
        }
        if (ctx == null) {
            return;
        }
        Map<String, Object> extra = ctx.getExtra();
        if (extra == null) {
            extra = new HashMap<>();
            ctx.setExtra(extra);
        }
        if (eventEmitter != null) {
            extra.put(AgentStreamEventEmitter.CONTEXT_KEY, eventEmitter);
            eventEmitter.agentStart();
        }
        if (asyncEmitter != null) {
            extra.put(BackgroundCompletionAsyncEventEmitter.CONTEXT_KEY, asyncEmitter);
            asyncEmitter.agentStart();
        }
    }

    private static McpAsyncTaskResultSink resolveAsyncTaskSink(AbilityManager abilityManager) {
        return abilityManager instanceof McpAsyncTaskResultSinkSource source
                ? source.getMcpAsyncTaskResultSink()
                : null;
    }

    private static AgentStreamEventEmitter resolveStreamEventEmitter(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getExtra() == null) {
            return null;
        }
        Object emitter = ctx.getExtra().get(AgentStreamEventEmitter.CONTEXT_KEY);
        return emitter instanceof AgentStreamEventEmitter eventEmitter ? eventEmitter : null;
    }

    private void emitTerminalOutcome(
            AgentCallbackContext ctx,
            AgentStreamEventEmitter eventEmitter,
            Map<String, Object> result) {
        if (eventEmitter != null) {
            eventEmitter.agentResult(result);
            eventEmitter.agentEnd();
        }
        BackgroundCompletionAsyncEventEmitter asyncEmitter = resolveBackgroundAsyncEventEmitter(ctx);
        if (asyncEmitter != null) {
            asyncEmitter.agentResult(result);
            asyncEmitter.agentEnd();
        }
    }

    private static BackgroundCompletionAsyncEventEmitter resolveBackgroundAsyncEventEmitter(
            AgentCallbackContext ctx) {
        if (ctx == null || ctx.getExtra() == null) {
            return null;
        }
        Object emitter = ctx.getExtra().get(BackgroundCompletionAsyncEventEmitter.CONTEXT_KEY);
        return emitter instanceof BackgroundCompletionAsyncEventEmitter asyncEmitter ? asyncEmitter : null;
    }

    private static void stampModelCallIteration(AgentCallbackContext ctx, int iteration) {
        if (ctx == null) {
            return;
        }
        Map<String, Object> extra = ctx.getExtra();
        if (extra == null) {
            extra = new HashMap<>();
            ctx.setExtra(extra);
        }
        extra.put("llm_iteration", iteration);
    }

    private static List<ToolMessage> invokeTools(
            AgentCallbackContext ctx,
            AbilityManager abilityManager,
            List<ToolCall> toolCalls,
            Session session,
            String agentTag) {

        AgentStreamEventEmitter eventEmitter = resolveStreamEventEmitter(ctx);
        BackgroundCompletionAsyncEventEmitter asyncEmitter = resolveBackgroundAsyncEventEmitter(ctx);
        if (eventEmitter != null || asyncEmitter != null) {
            for (ToolCall toolCall : toolCalls) {
                if (eventEmitter != null) {
                    eventEmitter.toolCallStart(toolCall.getId(), toolCall.getName());
                }
                if (asyncEmitter != null) {
                    asyncEmitter.toolCallStart(toolCall.getId(), toolCall.getName());
                }
            }
        }

        for (ToolCall toolCall : toolCalls) {
            Loggers.TOOL.info(
                    "[TOOL-CALL] start tool={}, callId={}, args={}",
                    toolCall.getName(),
                    toolCall.getId(),
                    toolCall.getArguments());
        }

        List<ToolMessage> toolMessages = new ArrayList<>();
        List<AbilityManager.ToolExecutionEntry> entries =
                abilityManager.execute(ctx, toolCalls, session, agentTag);
        for (int i = 0; i < entries.size(); i++) {
            AbilityManager.ToolExecutionEntry entry = entries.get(i);
            ToolCall toolCall = i < toolCalls.size() ? toolCalls.get(i) : null;
            if (entry.toolMessage() != null) {
                toolMessages.add(entry.toolMessage());
            }
            if (toolCall != null) {
                Loggers.TOOL.info(
                        "[TOOL-CALL] done tool={}, callId={}, result={}",
                        toolCall.getName(),
                        toolCall.getId(),
                        preview(entry.toolMessage() != null
                                ? String.valueOf(entry.toolMessage().getContent())
                                : String.valueOf(entry.result())));
                if (eventEmitter != null) {
                    eventEmitter.toolCallEnd(toolCall.getId(), toolCall.getName());
                    eventEmitter.toolResultEnd(toolCall.getId(), toolCall.getName(), "success");
                }
                if (asyncEmitter != null) {
                    asyncEmitter.toolCallEnd(toolCall.getId(), toolCall.getName());
                    asyncEmitter.toolResultEnd(toolCall.getId(), toolCall.getName(), "success");
                }
            }
        }
        return toolMessages;
    }

    private static void logTools(int iteration, List<ToolInfo> tools) {
        if (tools == null || tools.isEmpty()) {
            Loggers.AGENT.warn("ReactLoop iteration {}: no tools available", iteration + 1);
            return;
        }
        String names = tools.stream()
                .map(ToolInfo::getName)
                .collect(Collectors.joining(", "));
        Loggers.AGENT.info("ReactLoop iteration {}: tools=[{}]", iteration + 1, names);
    }

    private static List<ToolCall> filterValidToolCalls(List<ToolCall> toolCalls) {
        if (toolCalls == null || toolCalls.isEmpty()) {
            return List.of();
        }
        List<ToolCall> valid = new ArrayList<>();
        for (ToolCall toolCall : toolCalls) {
            if (toolCall != null && toolCall.getName() != null && !toolCall.getName().isBlank()) {
                valid.add(toolCall);
            }
        }
        return valid;
    }

    /**
     * Hook for subclasses to adjust tool calls after validation and before execution.
     * <p>
     * Planned toolCalls always execute (including same tool+query while another call is open);
     * duplicate filtering must not drop handoff of barge-interrupted remote delegations.
     */
    protected List<ToolCall> refineToolCallsBeforeExecution(
            List<ToolCall> toolCalls,
            AgentCallbackContext ctx,
            String userQuery) {
        return toolCalls;
    }

    private static void copyGateMetaFromInputs(AgentCallbackContext ctx, Map<String, Object> inputs) {
        if (ctx == null || ctx.getExtra() == null || inputs == null || inputs.isEmpty()) {
            return;
        }
        Object isTask = inputs.get(GatedToolCallKeys.META_IS_TASK);
        Object peerTools = inputs.get(GatedToolCallKeys.META_PEER_TOOLS);
        Object parkTools = inputs.get(GatedToolCallKeys.META_PARK_TOOLS);
        if (inputs.get("metadata") instanceof Map<?, ?> metadata) {
            if (isTask == null) {
                isTask = metadata.get(GatedToolCallKeys.META_IS_TASK);
            }
            if (peerTools == null) {
                peerTools = metadata.get(GatedToolCallKeys.META_PEER_TOOLS);
            }
            if (parkTools == null) {
                parkTools = metadata.get(GatedToolCallKeys.META_PARK_TOOLS);
            }
        }
        if (isTask != null) {
            ctx.getExtra().put(GatedToolCallKeys.META_IS_TASK, isTask);
        }
        if (peerTools != null) {
            ctx.getExtra().put(GatedToolCallKeys.META_PEER_TOOLS, peerTools);
        }
        if (parkTools != null) {
            ctx.getExtra().put(GatedToolCallKeys.META_PARK_TOOLS, parkTools);
        }
    }

    private static String requireQuery(Map<String, Object> inputs) {
        Object rawQuery = inputs.get("query");
        String query = rawQuery != null ? String.valueOf(rawQuery) : "";
        if (query.isBlank()) {
            throw new IllegalArgumentException("Input map must contain non-blank 'query'");
        }
        return query;
    }

    private static Map<String, Object> buildResult(String resultType, String output) {
        Map<String, Object> result = new HashMap<>();
        result.put("output", output);
        result.put("result_type", resultType);
        return result;
    }

    private static String preview(String text) {
        if (text == null) {
            return "";
        }
        return text.length() <= LOG_PREVIEW_MAX ? text : text.substring(0, LOG_PREVIEW_MAX) + "...";
    }

    private static String formatToolCalls(List<ToolCall> toolCalls) {
        if (toolCalls == null || toolCalls.isEmpty()) {
            return "[]";
        }
        return toolCalls.stream()
                .map(tc -> tc.getName() + "(id=" + tc.getId() + ")")
                .collect(Collectors.joining(", ", "[", "]"));
    }
}
