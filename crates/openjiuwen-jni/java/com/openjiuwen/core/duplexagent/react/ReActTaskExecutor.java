/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.base.UaTurnSeqSupport;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.controller.modules.TaskFilter;
import com.openjiuwen.core.duplexagent.matcher.coordinator.LlmPendingResult;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.duplexagent.stream.AgentStreamSessionSupport;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridgeRegistry;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationResultPublisher;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.duplexagent.async.progress.McpAsyncTaskProgressHolder;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.delegation.RemoteDelegationMcpTaskLifecycleRegistry;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Executes {@code react} tasks via {@link ReactLoop}.
 */
public final class ReActTaskExecutor extends TaskExecutor {

    public static final String TASK_TYPE = "react";

    private final ReactLoop reactLoop;
    private final DuplexHostAgent ownerAgent;

    public ReActTaskExecutor(
            TaskExecutorDependencies deps,
            ReactLoop reactLoop,
            DuplexHostAgent ownerAgent) {
        super(deps);
        this.reactLoop = reactLoop;
        this.ownerAgent = ownerAgent;
    }

    @Override
    public Iterator<ControllerOutputChunk> executeAbility(String taskId, AgentSessionApi session) {
        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty()) {
            throw new IllegalStateException("Task not found: " + taskId);
        }
        Task task = tasks.get(0);
        ReactTaskInputs inputs = extractTaskInputs(task);
        AbilityManager abilityManager = (AbilityManager) ownerAgent.getAbilityManager();
        String agentTag = ownerAgent.getCard() != null ? ownerAgent.getCard().getId() : null;

        Loggers.CONTROLLER.info(
                "[EXECUTOR] start sessionId={}, executorType={}, taskId={}, pending={}",
                session.getSessionId(),
                TASK_TYPE,
                taskId,
                inputs.pending() != null);

        Map<String, Object> result;
        int uaTurnSeq = UaTurnSeqSupport.resolveUaTurnSeq(task);
        boolean backgroundCompletion = BackgroundDelegationCompletionPayload.isBackgroundCompletionTask(task);
        boolean remoteProgress = RemoteDelegationProgressPayload.isRemoteDelegationProgressTask(task);
        boolean mcpAsyncProgress = McpAsyncTaskProgressPayload.isMcpAsyncTaskProgressTask(task);
        McpAsyncTaskProgressPayload mcpProgressPayload = null;
        ReactLoop.bindTaskScope(taskId);
        rememberHostA2aTaskBinding(session, taskId, task);
        if (uaTurnSeq >= 0) {
            ReactLoop.bindUaTurnSeq(uaTurnSeq);
        }
        if (backgroundCompletion || remoteProgress || mcpAsyncProgress) {
            ReactLoop.bindBackgroundCompletionRound(true);
        }
        if (remoteProgress) {
            ReactLoop.bindRemoteDelegationProgressStage(
                    RemoteDelegationProgressPayload.readProgressStage(task));
            ReactLoop.bindRemoteDelegationProgressPayload(
                    RemoteDelegationProgressPayload.readProgressPayload(task));
        } else if (mcpAsyncProgress) {
            ReactLoop.bindRemoteDelegationProgressStage(
                    McpAsyncTaskProgressPayload.readProgressStage(task));
            mcpProgressPayload = McpAsyncTaskProgressPayload.readProgressPayload(task);
            if (mcpProgressPayload == null) {
                mcpProgressPayload = McpAsyncTaskProgressHolder.peek(
                        McpAsyncTaskProgressPayload.readMcpTaskId(task));
            }
            ReactLoop.bindMcpAsyncTaskProgressPayload(mcpProgressPayload);
            TaskScopedAgentSessionApi.reopenStreamIfNeeded(session);
        }
        bindDeferredA2aTaskIdForExecution(task, mcpProgressPayload);
        session.updateState(Map.of(ReactLoop.REACT_LLM_OUTPUT_STREAMED, false));
        try {
            if (inputs.pending() != null) {
                Loggers.AGENT.info(
                        "[duplex-runtime] runtime=java-legacy op=react_task_executor.runFromPending taskId={}",
                        task != null ? task.getTaskId() : "?");
                result = reactLoop.runFromPending(
                        inputs.pending(),
                        session,
                        contextEngine,
                        abilityManager,
                        asBaseAgent(ownerAgent),
                        agentTag);
            } else {
                Loggers.AGENT.info(
                        "[duplex-runtime] runtime=java-legacy op=react_task_executor.run taskId={}",
                        task != null ? task.getTaskId() : "?");
                result = reactLoop.run(
                        inputs.userInput(),
                        session,
                        contextEngine,
                        abilityManager,
                        asBaseAgent(ownerAgent),
                        agentTag);
            }
            if (backgroundCompletion) {
                if (ownerAgent.publishBackgroundCompletionAsAsyncSummary()) {
                    BackgroundDelegationResultPublisher.publishCompletion(
                            abilityManager, session, task, result);
                }
                settleDeferredA2aHandoff(task, result);
            } else if (remoteProgress) {
                String stage = RemoteDelegationProgressPayload.readProgressStage(task);
                if (RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(stage)
                        || RemoteDelegationProgressPayload.STAGE_COMPLETED.equalsIgnoreCase(stage)
                        || RemoteDelegationProgressPayload.STAGE_FAILED.equalsIgnoreCase(stage)) {
                    RemoteDelegationMcpTaskLifecycleRegistry.markTerminal(
                            RemoteDelegationProgressPayload.readMcpTaskId(task), stage);
                }
            }
        } catch (RuntimeException e) {
            if (backgroundCompletion) {
                failDeferredA2aHandoff(task, e);
            }
            throw e;
        } finally {
            DeferredA2aHandoffSettle.clearA2aTaskId();
            ReactLoop.clearTaskScope();
        }

        Loggers.CONTROLLER.info(
                "[EXECUTOR] done sessionId={}, executorType={}, taskId={}, resultType={}",
                session.getSessionId(),
                TASK_TYPE,
                taskId,
                result != null ? result.get("result_type") : null);

        List<ControllerOutputChunk> chunks = List.of(
                new ControllerOutputChunk(
                        0,
                        new ControllerOutputPayload(
                                EventType.TASK_COMPLETION.getValue(),
                                List.of(new DataFrame.JsonDataFrame(
                                        streamingCompletionPayload(result, session)))),
                        true));

        return new Iterator<>() {
            private int index;

            @Override
            public boolean hasNext() {
                return index < chunks.size();
            }

            @Override
            public ControllerOutputChunk next() {
                return chunks.get(index++);
            }
        };
    }

    @Override
    public PauseCheckResult canPause(String taskId, AgentSessionApi session) {
        return new PauseCheckResult(false, "react task cannot be paused");
    }

    @Override
    public boolean pause(String taskId, AgentSessionApi session) {
        return false;
    }

    @Override
    public CancelCheckResult canCancel(String taskId, AgentSessionApi session) {
        return new CancelCheckResult(true, "");
    }

    @Override
    public boolean cancel(String taskId, AgentSessionApi session) {
        return true;
    }

    /**
     * When tokens were already streamed as {@code llm_output}, omit the full {@code output}
     * from task_completion to avoid replaying the entire answer over A2A/SSE.
     */
    static Map<String, Object> streamingCompletionPayload(
            Map<String, Object> result, AgentSessionApi session) {
        if (result == null || session == null || !AgentStreamSessionSupport.hasOutputStream(session)) {
            return result;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        Object resultType = result.get("result_type");
        if (resultType != null) {
            payload.put("result_type", resultType);
        }
        if ("input_required".equalsIgnoreCase(String.valueOf(resultType))) {
            Object output = result.get("output");
            if (output != null && !String.valueOf(output).isBlank()) {
                payload.put("output", String.valueOf(output));
            }
            return payload;
        }
        boolean llmOutputStreamed = Boolean.TRUE.equals(session.getState(ReactLoop.REACT_LLM_OUTPUT_STREAMED));
        Object output = result.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            if (Boolean.TRUE.equals(result.get("error"))
                    || !llmOutputStreamed
                    || Boolean.TRUE.equals(result.get("_force_finish"))) {
                payload.put("output", String.valueOf(output));
            }
        }
        if (Boolean.TRUE.equals(result.get("error"))) {
            payload.put("error", true);
            Object message = result.get("message");
            if (message != null && !String.valueOf(message).isBlank()) {
                payload.put("message", message);
            }
        }
        return payload;
    }

    @SuppressWarnings("unchecked")
    private static ReactTaskInputs extractTaskInputs(Task task) {
        if (task.getInputs() == null || task.getInputs().isEmpty()) {
            throw new IllegalArgumentException("react task missing inputs");
        }
        Map<String, Object> userInput = null;
        LlmPendingResult pending = null;
        for (Object input : task.getInputs()) {
            if (input instanceof LlmPendingResult llmPending) {
                pending = llmPending;
            } else if (input instanceof Map<?, ?> map) {
                // Prefer the Map carrying the user's `query` as userInput; only fall
                // back to the first Map when no query-bearing Map exists.
                //
                // Background: a react task's inputs round-trip through the Rust
                // TaskManager (addTask serializes to Rust, getTask deserializes
                // back). A `LlmPendingResult` object degrades to a generic Map
                // (carrying response/user_message/event/pending_tasks/
                // complete_time_ms) across that JSON boundary. The prior last-wins
                // `userInput = (Map) map` let that pending-Map overwrite the real
                // {query:...} user-input Map, so requireQuery threw
                // "Input map must contain non-blank 'query'" before the tool loop
                // ever ran (cases 3/4/5). Picking the query-bearing Map restores
                // the correct userInput; the (still-Map) pending is left
                // non-LlmPendingResult so it falls to null and reactLoop.run
                // re-invokes the model instead of runFromPending.
                if (map.containsKey("query")) {
                    userInput = (Map<String, Object>) map;
                } else if (userInput == null) {
                    userInput = (Map<String, Object>) map;
                }
            }
        }
        if (userInput == null) {
            throw new IllegalArgumentException("react task inputs must include user input Map");
        }
        return new ReactTaskInputs(userInput, pending);
    }

    private record ReactTaskInputs(Map<String, Object> userInput, LlmPendingResult pending) {
    }

    private static BaseAgent asBaseAgent(DuplexHostAgent ownerAgent) {
        if (ownerAgent instanceof BaseAgent baseAgent) {
            return baseAgent;
        }
        throw new IllegalStateException(
                "DuplexHostAgent must also be a BaseAgent: "
                        + (ownerAgent != null ? ownerAgent.getClass().getName() : "null"));
    }

    /**
     * Re-bind the inbound A2A task id on the React worker thread. {@link RunnerA2aAgentHandler}
     * sets ThreadLocal on the A2A handler thread only; tool rails and MCP handoff run here.
     */
    private static void bindDeferredA2aTaskIdForExecution(
            Task task,
            McpAsyncTaskProgressPayload mcpProgressPayload) {
        String a2aTaskId = readDeferredA2aTaskId(task);
        if ((a2aTaskId == null || a2aTaskId.isBlank()) && mcpProgressPayload != null) {
            a2aTaskId = mcpProgressPayload.getA2aTaskId();
        }
        if (a2aTaskId != null && !a2aTaskId.isBlank()) {
            DeferredA2aHandoffSettle.bindA2aTaskId(a2aTaskId);
        }
    }

    private static String readDeferredA2aTaskId(Task task) {
        if (task == null || task.getMetadata() == null) {
            return null;
        }
        Object deferred = task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (deferred != null && !String.valueOf(deferred).isBlank()) {
            return String.valueOf(deferred);
        }
        Object remote = task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_A2A_TASK_ID);
        if (remote != null && !String.valueOf(remote).isBlank()) {
            return String.valueOf(remote);
        }
        return null;
    }

    private static void rememberHostA2aTaskBinding(AgentSessionApi session, String hostTaskId, Task task) {
        if (session == null || hostTaskId == null || task == null || task.getMetadata() == null) {
            return;
        }
        Object a2aTaskId = task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (a2aTaskId == null || String.valueOf(a2aTaskId).isBlank()) {
            return;
        }
        Map<String, Object> map = new LinkedHashMap<>();
        Object existing = session.getState(InFlightDelegationKeys.STATE_HOST_A2A_TASK_MAP);
        if (existing instanceof Map<?, ?> existingMap) {
            existingMap.forEach((key, value) -> map.put(String.valueOf(key), value));
        }
        map.put(hostTaskId, String.valueOf(a2aTaskId));
        session.updateState(Map.of(InFlightDelegationKeys.STATE_HOST_A2A_TASK_MAP, map));
    }

    private static void settleDeferredA2aHandoff(Task task, Map<String, Object> result) {
        if (task == null || task.getMetadata() == null) {
            return;
        }
        Object a2aTaskId = task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (a2aTaskId == null || String.valueOf(a2aTaskId).isBlank()) {
            return;
        }
        String a2aTaskIdText = String.valueOf(a2aTaskId);
        Map<String, Object> settle = new LinkedHashMap<>();
        if (result != null) {
            settle.putAll(result);
        }
        if (settle.get("result_type") == null || String.valueOf(settle.get("result_type")).isBlank()) {
            settle.put("result_type", "answer");
        }
        // Background A*d is for SA async display 鈥?normalize non-settling leftovers to answer.
        if ("background_delegation_handoff".equalsIgnoreCase(String.valueOf(settle.get("result_type")))) {
            settle.put("result_type", "answer");
        }
        // Prefer notify_sa_msg message already folded into output; keep settle payload shortish —
        // POI body may be present from U*d force-finish, but never invent from raw search tool JSON.
        Object output = settle.get("output");
        if (output == null || String.valueOf(output).isBlank()) {
            output = settle.get("response");
        }
        if (output != null && !String.valueOf(output).isBlank()) {
            settle.put("output", String.valueOf(output));
        } else {
            settle.put("output", "后台委派结果已同步");
        }
        // MCP long-hang still owns this A2A task: publish startup text as progress and keep
        // the stream open for working / input_required / cancelled / completed.
        if (AsyncDelegationBridgeRegistry.hasBridgeForA2aTaskId(a2aTaskIdText)
                && !isInputRequiredType(settle.get("result_type"))
                && !"error".equalsIgnoreCase(String.valueOf(settle.get("result_type")))) {
            settle.put("result_type", DeferredA2aHandoffSettle.RESULT_TYPE_DELEGATION_PROGRESS);
            Object metaObj = settle.get("_meta");
            Map<String, Object> meta = metaObj instanceof Map<?, ?> raw
                    ? stringifyMeta(raw)
                    : new LinkedHashMap<>();
            meta.putIfAbsent("stage", "working");
            settle.put("_meta", meta);
        }
        DeferredA2aHandoffSettle.complete(a2aTaskIdText, settle);
    }

    private static boolean isInputRequiredType(Object resultType) {
        return resultType != null
                && "input_required".equalsIgnoreCase(String.valueOf(resultType).trim());
    }

    private static Map<String, Object> stringifyMeta(Map<?, ?> raw) {
        Map<String, Object> meta = new LinkedHashMap<>();
        raw.forEach((key, value) -> meta.put(String.valueOf(key), value));
        return meta;
    }

    private static void failDeferredA2aHandoff(Task task, Throwable error) {
        if (task == null || task.getMetadata() == null) {
            return;
        }
        Object a2aTaskId = task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (a2aTaskId == null || String.valueOf(a2aTaskId).isBlank()) {
            return;
        }
        DeferredA2aHandoffSettle.fail(String.valueOf(a2aTaskId), error);
    }
}
