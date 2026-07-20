/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.controller.CockpitControllerConfigSupport;
import com.openjiuwen.core.controller.CockpitControllerParallelSupport;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.ua.NoOpUaCommitListener;
import com.openjiuwen.core.controller.modules.ua.UaCommitHelper;
import com.openjiuwen.core.controller.modules.ua.UaCommitListener;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.controller.schema.TaskStatus;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.controller.react.MessageStamper;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.singleagent.AbilityManager;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * Shared logic for turning a {@link MatchResult} into tasks or direct answers.
 */
public final class MatcherResultHandler {

    private static final String SYNTHETIC_TA_ASSISTANT_TEXT = "Tool completed.";

    private MatcherResultHandler() {
    }

    public static void handleForTaskScheduler(
            MatchResult matchResult,
            Event event,
            AgentSessionApi session,
            MatcherRegistry matcherRegistry,
            ContextEngine contextEngine,
            TaskManager taskManager,
            Object abilityManager,
            ControllerConfig config
    ) {
        handleForTaskScheduler(
                matchResult,
                event,
                session,
                matcherRegistry,
                contextEngine,
                taskManager,
                abilityManager,
                config,
                0,
                new NoOpUaCommitListener());
    }

    public static void handleForTaskScheduler(
            MatchResult matchResult,
            Event event,
            AgentSessionApi session,
            MatcherRegistry matcherRegistry,
            ContextEngine contextEngine,
            TaskManager taskManager,
            Object abilityManager,
            ControllerConfig config,
            int uaTurnSeq,
            UaCommitListener listener) {
        if (CockpitControllerConfigSupport.isSessionUaAtomicityEnabled(config)) {
            handleWithUaAtomicity(
                    matchResult,
                    event,
                    session,
                    matcherRegistry,
                    contextEngine,
                    taskManager,
                    abilityManager,
                    config,
                    uaTurnSeq,
                    listener);
            return;
        }

        if (matchResult.presetAnswer() != null) {
            emitPresetAnswer(matchResult, event, session, config);
            Loggers.CONTROLLER.info(
                    "Matcher {} returned presetAnswer directly",
                    matchResult.matcherId()
            );
            return;
        }

        handleMatcherTask(
                matchResult,
                event,
                session,
                matcherRegistry,
                contextEngine,
                taskManager,
                abilityManager,
                config);
    }

    private static void handleWithUaAtomicity(
            MatchResult matchResult,
            Event event,
            AgentSessionApi session,
            MatcherRegistry matcherRegistry,
            ContextEngine contextEngine,
            TaskManager taskManager,
            Object abilityManager,
            ControllerConfig config,
            int uaTurnSeq,
            UaCommitListener listener) {
        String query = MatcherQueryUtils.extractQuery(event);
        String sessionId = session.getSessionId();
        ModelContext modelContext = resolveOrCreateContext(contextEngine, session);

        if (matchResult.presetAnswer() != null) {
            String answer = String.valueOf(matchResult.presetAnswer());
            String taskRef = resolveTaskRef(event);
            if (modelContext != null) {
                UaCommitHelper.commitUaPair(
                        modelContext, query, answer, taskRef, uaTurnSeq, sessionId, listener);
            }
            emitPresetAnswer(matchResult, event, session, config);
            Loggers.CONTROLLER.info(
                    "Matcher {} returned presetAnswer with UA commit",
                    matchResult.matcherId());
            return;
        }

        TaskMatcher matcher = matcherRegistry.getMatcherById(matchResult.matcherId());
        Task task = new Task();
        task.setSessionId(sessionId);
        String taskId = resolveTaskId(event);
        task.setTaskId(taskId);
        task.setTaskType(resolveTaskType(matchResult, config));
        task.setDescription(query);
        task.setPriority(config != null ? config.getDefaultTaskPriority() : 1);
        task.setContextId(sessionId + "_" + task.getTaskId());

        if (matcher != null) {
            MatchContext matchContext = MatchContext.fromSession(session, contextEngine);
            List<ToolCall> toolCalls = matcher.buildToolCalls(matchResult, matchContext, task);
            AssistantMessage assistantMessage = matcher.buildAssistantMessage(toolCalls, matchResult);

            if (modelContext != null) {
                UaCommitHelper.commitUaPair(
                        modelContext,
                        query,
                        assistantMessage,
                        task.getTaskId(),
                        uaTurnSeq,
                        sessionId,
                        listener);
            }

            setTaskInputs(
                    task,
                    matchResult,
                    toolCalls,
                    config,
                    session,
                    abilityManager,
                    modelContext,
                    task.getTaskId(),
                    true);

            task.setStatus(TaskStatus.SUBMITTED);
            taskManager.addTask(task);
            Loggers.CONTROLLER.info(
                    "Matcher {} created task {} with UA commit, taskType={}",
                    matchResult.matcherId(),
                    task.getTaskId(),
                    task.getTaskType());
            return;
        }

        setTaskInputs(task, matchResult, null, config, session, abilityManager, null, task.getTaskId(), false);
        task.setStatus(TaskStatus.SUBMITTED);
        taskManager.addTask(task);
        Loggers.CONTROLLER.warning(
                "Matcher {} not found in registry, created fallback task {}",
                matchResult.matcherId(),
                task.getTaskId());
    }

    private static void handleMatcherTask(
            MatchResult matchResult,
            Event event,
            AgentSessionApi session,
            MatcherRegistry matcherRegistry,
            ContextEngine contextEngine,
            TaskManager taskManager,
            Object abilityManager,
            ControllerConfig config) {
        TaskMatcher matcher = matcherRegistry.getMatcherById(matchResult.matcherId());
        Task task = new Task();
        task.setSessionId(session.getSessionId());
        task.setTaskId(resolveTaskId(event));
        task.setTaskType(resolveTaskType(matchResult, config));
        task.setDescription(MatcherQueryUtils.extractQuery(event));
        task.setPriority(config != null ? config.getDefaultTaskPriority() : 1);
        task.setContextId(session.getSessionId() + "_" + task.getTaskId());

        if (matcher != null) {
            MatchContext matchContext = MatchContext.fromSession(session, contextEngine);
            List<ToolCall> toolCalls = matcher.buildToolCalls(matchResult, matchContext, task);
            AssistantMessage assistantMessage = matcher.buildAssistantMessage(toolCalls, matchResult);

            ModelContext modelContext = resolveOrCreateContext(contextEngine, session);
            if (modelContext != null) {
                modelContext.addMessages(
                        MessageStamper.stamp(List.of(assistantMessage), task.getTaskId()));
            }

            setTaskInputs(
                    task,
                    matchResult,
                    toolCalls,
                    config,
                    session,
                    abilityManager,
                    modelContext,
                    task.getTaskId(),
                    false);

            task.setStatus(TaskStatus.SUBMITTED);
            taskManager.addTask(task);
            Loggers.CONTROLLER.info(
                    "Matcher {} created task {} with taskType={}",
                    matchResult.matcherId(),
                    task.getTaskId(),
                    task.getTaskType()
            );
            return;
        }

        setTaskInputs(task, matchResult, null, config, session, abilityManager, null, task.getTaskId(), false);

        task.setStatus(TaskStatus.SUBMITTED);
        taskManager.addTask(task);
        Loggers.CONTROLLER.warning(
                "Matcher {} not found in registry, created fallback task {}",
                matchResult.matcherId(),
                task.getTaskId()
        );
    }

    public static void sendCompletionSignal(AgentSessionApi session) {
        ControllerOutputChunk completionChunk = new ControllerOutputChunk(
                0,
                ControllerOutputPayload.allTasksProcessed(
                        "All tasks have been successfully processed"
                ),
                true
        );
        session.writeStream(completionChunk);
    }

    private static void emitPresetAnswer(
            MatchResult matchResult,
            Event event,
            AgentSessionApi session,
            ControllerConfig config) {
        String answer = String.valueOf(matchResult.presetAnswer());
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("output", answer);
        payload.put("result_type", "answer");

        String streamTaskId = CockpitControllerParallelSupport.resolveStreamTaskId(event);
        if (CockpitControllerConfigSupport.isParallelSessionQueriesEnabled(config) && streamTaskId != null) {
            ControllerOutputPayload completionPayload = new ControllerOutputPayload(
                    EventType.TASK_COMPLETION.getValue(),
                    List.of(new DataFrame.JsonDataFrame(payload)),
                    Map.of(CockpitControllerParallelSupport.TASK_ID_METADATA_KEY, streamTaskId));
            CockpitControllerParallelSupport.writeStreamForTask(
                    session,
                    streamTaskId,
                    new ControllerOutputChunk(0, completionPayload, true));
            return;
        }

        session.writeStream(new OutputSchema("answer", 0, payload));
        sendCompletionSignal(session);
    }

    private static String resolveTaskId(Event event) {
        return resolveTaskRef(event);
    }

    private static String resolveTaskRef(Event event) {
        String streamTaskId = CockpitControllerParallelSupport.resolveStreamTaskId(event);
        return streamTaskId != null ? streamTaskId : UUID.randomUUID().toString();
    }

    /**
     * Aligns with {@link com.openjiuwen.core.controller.react.ReactLoop}: use
     * {@code default_context_id} ({@code createContext(null, ...)}) for the shared session buffer.
     */
    private static ModelContext resolveOrCreateContext(ContextEngine contextEngine, AgentSessionApi session) {
        String sessionId = session.getSessionId();
        ModelContext modelContext = contextEngine.getContext(null, sessionId);
        if (modelContext != null) {
            return modelContext;
        }
        return contextEngine.createContext(null, session, null, null, null);
    }

    private static void setTaskInputs(
            Task task,
            MatchResult matchResult,
            List<ToolCall> toolCalls,
            ControllerConfig config,
            AgentSessionApi session,
            Object abilityManager,
            ModelContext modelContext,
            String taskId
    ) {
        setTaskInputs(
                task, matchResult, toolCalls, config, session, abilityManager, modelContext, taskId, false);
    }

    private static void setTaskInputs(
            Task task,
            MatchResult matchResult,
            List<ToolCall> toolCalls,
            ControllerConfig config,
            AgentSessionApi session,
            Object abilityManager,
            ModelContext modelContext,
            String taskId,
            boolean taAtomicityEnabled
    ) {
        if (toolCalls != null && !toolCalls.isEmpty()) {
            if (shouldDispatchImmediately(config)) {
                dispatchToolCalls(toolCalls, session, abilityManager, modelContext, taskId, taAtomicityEnabled);
            }
            task.setInputs(new ArrayList<>(toolCalls));
        } else if (matchResult.params() != null) {
            task.setInputs(List.of(matchResult.params()));
        } else {
            task.setInputs(List.of());
        }
    }

    private static boolean shouldDispatchImmediately(ControllerConfig config) {
        return CockpitControllerConfigSupport.isImmediateMatcherToolDispatchEnabled(config);
    }

    private static void dispatchToolCalls(
            List<ToolCall> toolCalls,
            AgentSessionApi session,
            Object abilityManager,
            ModelContext modelContext,
            String taskId
    ) {
        dispatchToolCalls(toolCalls, session, abilityManager, modelContext, taskId, false);
    }

    private static void dispatchToolCalls(
            List<ToolCall> toolCalls,
            AgentSessionApi session,
            Object abilityManager,
            ModelContext modelContext,
            String taskId,
            boolean taAtomicityEnabled
    ) {
        if (!(abilityManager instanceof AbilityManager manager)) {
            Loggers.CONTROLLER.warning("Immediate matcher tool dispatch requires AbilityManager");
            return;
        }

        List<ToolMessage> toolMessages = new ArrayList<>();
        for (ToolCall toolCall : toolCalls) {
            try {
                AbilityManager.ToolExecutionEntry entry = manager.executeSingleToolCall(toolCall, session, "");
                if (entry.toolMessage() != null) {
                    toolMessages.add(entry.toolMessage());
                }
            } catch (Exception e) {
                Loggers.CONTROLLER.error(
                        "Immediate matcher tool dispatch failed for {}: {}",
                        toolCall.getName(),
                        e.getMessage()
                );
            }
        }

        if (modelContext == null || toolMessages.isEmpty()) {
            return;
        }
        if (taAtomicityEnabled) {
            UaCommitHelper.commitTaPair(
                    modelContext,
                    toolMessages,
                    AssistantMessage.builder().content(SYNTHETIC_TA_ASSISTANT_TEXT).build(),
                    taskId,
                    0);
            return;
        }
        modelContext.addMessages(MessageStamper.stamp(new ArrayList<>(toolMessages), taskId));
    }

    private static String resolveTaskType(MatchResult matchResult, ControllerConfig config) {
        if (matchResult.taskType() != null && !matchResult.taskType().isBlank()) {
            return matchResult.taskType();
        }
        return CockpitControllerConfigSupport.resolveDefaultTaskType(config);
    }
}
