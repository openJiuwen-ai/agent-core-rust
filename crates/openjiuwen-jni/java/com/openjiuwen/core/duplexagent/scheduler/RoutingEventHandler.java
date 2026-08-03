/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.scheduler;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.react.ReActTaskExecutor;
import com.openjiuwen.core.duplexagent.matcher.MatcherRegistry;
import com.openjiuwen.core.duplexagent.matcher.MatchContext;
import com.openjiuwen.core.duplexagent.matcher.MatcherQueryUtils;
import com.openjiuwen.core.duplexagent.matcher.MatcherResultHandler;
import com.openjiuwen.core.duplexagent.matcher.coordinator.CoordinatorResult;
import com.openjiuwen.core.duplexagent.matcher.coordinator.LlmPendingResult;
import com.openjiuwen.core.duplexagent.matcher.coordinator.ParallelCoordination;
import com.openjiuwen.core.duplexagent.matcher.coordinator.ParallelCoordinator;
import com.openjiuwen.core.duplexagent.matcher.coordinator.ReactLlmRunner;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.duplexagent.base.DuplexControllerParallelSupport;
import com.openjiuwen.core.duplexagent.base.UaTurnSeqSupport;
import com.openjiuwen.core.duplexagent.ua.NoOpUaCommitListener;
import com.openjiuwen.core.duplexagent.ua.SessionUaGate;
import com.openjiuwen.core.duplexagent.ua.UaCommitListener;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.controller.schema.TaskStatus;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter;
import com.openjiuwen.core.duplexagent.delegation.InFlightPlaceholderService;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventHandlerInput;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskScheduler;
import com.openjiuwen.core.controller.modules.TaskFilter;
import com.openjiuwen.core.controller.ControllerConfig;

/**
 * Routes user input via Matcher + LLM parallel coordination, or to react {@link Task}.
 */
public final class RoutingEventHandler extends EventHandler {

    private final ReactLoop reactLoop;
    private final DuplexHostAgent ownerAgent;
    private MatcherRegistry matcherRegistry;
    private SessionUaGate sessionUaGate;
    private UaCommitListener uaCommitListener = new NoOpUaCommitListener();

    public RoutingEventHandler(ReactLoop reactLoop, DuplexHostAgent ownerAgent) {
        this.reactLoop = reactLoop;
        this.ownerAgent = ownerAgent;
    }

    public void setMatcherRegistry(MatcherRegistry matcherRegistry) {
        this.matcherRegistry = matcherRegistry;
    }

    public SessionUaGate getSessionUaGate() {
        return sessionUaGate;
    }

    public void setSessionUaGate(SessionUaGate sessionUaGate) {
        this.sessionUaGate = sessionUaGate;
    }

    public UaCommitListener getUaCommitListener() {
        return uaCommitListener;
    }

    public void setUaCommitListener(UaCommitListener uaCommitListener) {
        this.uaCommitListener = uaCommitListener != null ? uaCommitListener : new NoOpUaCommitListener();
    }

    @Override
    public Map<String, Object> handleInput(EventHandlerInput inputs) {
        if (!(inputs.getEvent() instanceof InputEvent event)) {
            return null;
        }
        AgentSessionApi session = inputs.getSession();
        if (BackgroundDelegationCompletionPayload.isBackgroundCompletionInput(event)) {
            if (!DuplexControllerConfigSupport.isBackgroundCompletionEventEnabled(config)) {
                return null;
            }
            // U* / U*d must not commit T*A* for other in-flight hosts on the sticky session.
            Map<String, Object> userInput = extractUserInput(event);
            createReactTask(session, userInput, null, "background_delegation_complete", event, -1);
            return null;
        }
        if (RemoteDelegationProgressPayload.isRemoteDelegationProgressInput(event)) {
            Map<String, Object> userInput = extractUserInput(event);
            createReactTask(session, userInput, null, "remote_delegation_progress", event, -1);
            return null;
        }
        if (McpAsyncTaskProgressPayload.isMcpAsyncTaskProgressInput(event)) {
            Map<String, Object> userInput = extractUserInput(event);
            createReactTask(session, userInput, null, "mcp_async_task_progress", event, -1);
            return null;
        }

        int uaTurnSeq = registerUaTurnAndAwait(session);
        UaTurnSeqSupport.stampUaTurnSeq(event, uaTurnSeq);
        commitInFlightPlaceholdersIfEnabled(session, uaTurnSeq);
        Map<String, Object> userInput = extractUserInput(event);

        if (ParallelCoordination.isEnabled(config, matcherRegistry)) {
            return handleInputWithParallelCoordination(event, session, userInput, uaTurnSeq);
        }

        createReactTask(session, userInput, null, "no_matcher", event, uaTurnSeq);
        return null;
    }

    private Map<String, Object> handleInputWithParallelCoordination(
            InputEvent event,
            AgentSessionApi session,
            Map<String, Object> userInput,
            int uaTurnSeq) {
        String query = MatcherQueryUtils.extractQuery(event);
        MatchContext matchContext = MatchContext.fromSession(session, contextEngine);
        if (DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config)) {
            matchContext.configureSessionUaAtomicity(true);
        }
        AbilityManager abilityManager = (AbilityManager) ownerAgent.getAbilityManager();

        double eventTimeout = config != null ? config.getEventTimeout() : 300.0;
        ReactLlmRunner.PlanInvoker planInvoker = (inputEvent, inputSession) ->
                reactLoop.invokePlanModelOnly(
                        inputEvent, inputSession, contextEngine, abilityManager);
        ParallelCoordinator coordinator = new ParallelCoordinator(
                matcherRegistry,
                planInvoker,
                eventTimeout
        );

        CoordinatorResult result = coordinator.coordinate(query, matchContext, event, session);
        if (result.isMatcher()) {
            MatcherResultHandler.handleForTaskScheduler(
                    result.getMatchResult(),
                    event,
                    session,
                    matcherRegistry,
                    contextEngine,
                    taskManager,
                    abilityManager,
                    config,
                    uaTurnSeq,
                    uaCommitListener);
            Loggers.CONTROLLER.info(
                    "[PARALLEL-COORDINATOR] route sessionId={}, taskType={}, matcherId={}, reason=matched",
                    session.getSessionId(),
                    result.getMatchResult().taskType(),
                    result.getMatchResult().matcherId());
            return null;
        }
        if (result.isLlm()) {
            createReactTask(session, userInput, result.getLlmPending(), "llm_fallback", event, uaTurnSeq);
            return null;
        }
        throw ErrorHelper.buildError(
                StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                "error_msg",
                result.getErrorMessage() != null ? result.getErrorMessage() : "Parallel coordination failed"
        );
    }

    private int registerUaTurnAndAwait(AgentSessionApi session) {
        if (!DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config)
                || sessionUaGate == null
                || session == null) {
            return -1;
        }
        String sessionId = session.getSessionId();
        int uaTurnSeq = sessionUaGate.registerTurn(sessionId);
        sessionUaGate.awaitPriorFirstA(sessionId, uaTurnSeq);
        return uaTurnSeq;
    }

    private void createReactTask(
            AgentSessionApi session,
            Map<String, Object> userInput,
            LlmPendingResult pending,
            String reason,
            InputEvent event,
            int uaTurnSeq) {
        String taskId = DuplexControllerParallelSupport.resolveStreamTaskId(event);
        if (taskId == null) {
            taskId = UUID.randomUUID().toString();
        }
        Task task = new Task(session.getSessionId(), taskId, ReActTaskExecutor.TASK_TYPE);
        if (pending != null) {
            task.setInputs(List.of(userInput, pending));
        } else {
            task.setInputs(List.of(userInput));
        }
        UaTurnSeqSupport.stampUaTurnSeq(task, uaTurnSeq);
        BackgroundDelegationCompletionPayload.copyCompletionMetadata(event, task);
        RemoteDelegationProgressPayload.copyProgressMetadata(event, task);
        McpAsyncTaskProgressPayload.copyProgressMetadata(event, task);
        copyDeferredA2aTaskId(event, task);
        task.setStatus(TaskStatus.SUBMITTED);
        task.setPriority(config != null ? config.getDefaultTaskPriority() : 1);
        Loggers.CONTROLLER.info(
                "[EXECUTOR] route sessionId={}, taskType={}, taskId={}, reason={}, pending={}",
                session.getSessionId(),
                task.getTaskType(),
                task.getTaskId(),
                reason,
                pending != null);
        taskManager.addTask(task);
        // Sticky parallel A2A streams each own an AgentSessionApi instance with the same
        // sessionId. Bind this React task to the event's session so U*d / siblings never
        // fall back to sessions.get(sessionId) and write/postRun on a peer stream.
        if (taskScheduler instanceof DuplexTaskScheduler duplexScheduler) {
            duplexScheduler.registerTaskSession(task.getTaskId(), session);
        }
    }

    @Override
    public Map<String, Object> handleTaskInteraction(EventHandlerInput inputs) {
        return null;
    }

    @Override
    public Map<String, Object> handleTaskCompletion(EventHandlerInput inputs) {
        return null;
    }

    @Override
    public Map<String, Object> handleTaskFailed(EventHandlerInput inputs) {
        return null;
    }

    private void commitInFlightPlaceholdersIfEnabled(AgentSessionApi session, int uaTurnSeq) {
        if (!DuplexControllerConfigSupport.isInFlightDelegationPlaceholderEnabled(config)
                || session == null) {
            return;
        }
        InFlightPlaceholderService.CommitResult commitResult =
                InFlightPlaceholderService.commitPlaceholdersForNewUserTurn(
                        contextEngine, session, uaTurnSeq, resolveInFlightSyntheticTaFormatter());
        cancelSupersededHostTasks(commitResult);
    }

    private void cancelSupersededHostTasks(InFlightPlaceholderService.CommitResult commitResult) {
        if (commitResult == null || commitResult.supersededHostTaskIds().isEmpty()) {
            return;
        }
        // Do NOT interrupt the host React thread here: barge often lands after the model has
        // already planned *-agent toolCalls but before A2A starts. Host cooperatively handoffs
        // those planned calls then force-finishes (see ReactLoop after_model / after_tool_handoff).
        // Interrupt cancel previously starved navi A2A entirely while T*A* claimed "仍在后台".
        Loggers.CONTROLLER.info(
                "Superseded host React tasks marked for cooperative handoff/finish (no interrupt) taskIds={}",
                commitResult.supersededHostTaskIds());
    }

    private InFlightSyntheticTaFormatter resolveInFlightSyntheticTaFormatter() {
        if (ownerAgent == null) {
            return InFlightSyntheticTaFormatter.DEFAULT;
        }
        InFlightSyntheticTaFormatter formatter = ownerAgent.getInFlightSyntheticTaFormatter();
        return formatter != null ? formatter : InFlightSyntheticTaFormatter.DEFAULT;
    }

    private static void copyDeferredA2aTaskId(InputEvent event, Task task) {
        if (event == null || task == null || event.getMetadata() == null) {
            return;
        }
        Object a2aTaskId = event.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (a2aTaskId == null || String.valueOf(a2aTaskId).isBlank()) {
            return;
        }
        if (task.getMetadata() == null) {
            task.setMetadata(new HashMap<>());
        }
        task.getMetadata().put(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID, String.valueOf(a2aTaskId));
    }

    private static Map<String, Object> extractUserInput(InputEvent event) {
        Map<String, Object> result = new HashMap<>();
        if (event.getInputData() == null) {
            return result;
        }
        for (DataFrame frame : event.getInputData()) {
            if (frame instanceof DataFrame.JsonDataFrame jsonFrame && jsonFrame.data() != null) {
                result.putAll(jsonFrame.data());
                return result;
            }
            if (frame instanceof DataFrame.TextDataFrame textFrame && textFrame.text() != null) {
                result.put("query", textFrame.text());
                return result;
            }
        }
        return result;
    }
}

