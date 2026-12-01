/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller;

import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.controller.modules.TaskFilter;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskManagerState;
import com.openjiuwen.core.controller.modules.TaskScheduler;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.controller.schema.TaskStatus;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.StreamMode;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/**
 * Orchestrates task scheduling, event dispatch, and streaming for an agent run.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (ctor, {@code init},
 * getters/setters, {@code addTaskExecutor}, {@code start}/{@code stop}, {@code invoke},
 * {@code stream}) mirrors the vendored {@code openjiuwen_src} original so the consuming
 * subclass {@code CockpitController} compiles, overrides ({@code init}/{@code setEventHandler}/
 * {@code stream}) and reflection-based field access ({@code ControllerAccess}) work unchanged.
 * The behavioral backing is the Rust {@code Controller} via a JNI bridge (full behavior sink +
 * native registration lands in Phase 3d).
 *
 * <p>Field names (card, config, abilityManager, contextEngine, taskManager, eventQueue,
 * taskScheduler, eventHandler, started) are deliberately identical to the original because
 * the app's {@code ControllerAccess} reflects into them.
 *
 * <p>Until the native side is wired, {@code start}/{@code invoke}/{@code stream} raise
 * {@link UnsupportedOperationException}; {@code init} wires the module composition in Java
 * (metadata only) so getters return non-null instances.
 *
 * <p>Mirrors Python's {@code openjiuwen.core.controller.base.Controller}.
 */
public class Controller {

    // 以下成员为包级可见：同包的 ControllerAccess 需要直接读写，避免反射提升可访问性。
    BaseCard card;
    Object abilityManager;
    ControllerConfig config;
    ContextEngine contextEngine;
    TaskManager taskManager;
    EventQueue eventQueue;
    TaskScheduler taskScheduler;
    EventHandler eventHandler;
    volatile boolean started = false;

    public Controller() {
    }

    public void init(
            BaseCard card,
            ControllerConfig config,
            Object abilityManager,
            ContextEngine contextEngine) {
        this.card = card;
        this.config = config;
        this.abilityManager = abilityManager;
        this.contextEngine = contextEngine;
        this.taskManager = new TaskManager(config);
        this.eventQueue = new EventQueue(config);
        this.taskScheduler = new TaskScheduler(
                config, taskManager, contextEngine, abilityManager, eventQueue, card
        );
    }

    public EventQueue getEventQueue() {
        return eventQueue;
    }

    public ControllerConfig getConfig() {
        return config;
    }

    public void setConfig(ControllerConfig config) {
        this.config = config;
        // Re-propagate to the event handler so a late setConfig (e.g.
        // DuplexReActAgent calling controller.setConfig(flagTrueConfig) AFTER
        // setEventHandler ran in the constructor with the default flag-false config)
        // reaches the handler. Without this the RoutingEventHandler keeps the default
        // config and ParallelCoordination.isEnabled returns false (no_matcher) even
        // though the flag was later set on the controller.
        //
        // Unlike the vendored openjiuwen_src original (which also re-pushes config to
        // taskManager/eventQueue/taskScheduler), these three hold their config in
        // `final` fields here and treat it as immutable post-construction - their
        // setConfig is intentionally a stub. The demo boot path never relied on
        // re-propagating to them (the prior no-op setConfig worked), so we skip them.
        if (eventHandler != null) {
            eventHandler.setConfig(config);
        }
    }

    public ContextEngine getContextEngine() {
        return contextEngine;
    }

    public void setContextEngine(ContextEngine contextEngine) {
        this.contextEngine = contextEngine;
    }

    public Object getAbilityManager() {
        return abilityManager;
    }

    public void setAbilityManager(Object abilityManager) {
        this.abilityManager = abilityManager;
    }

    public TaskManager getTaskManager() {
        return taskManager;
    }

    public TaskScheduler getTaskScheduler() {
        return taskScheduler;
    }

    public EventHandler getEventHandler() {
        return eventHandler;
    }

    public void setEventHandler(EventHandler eventHandler) {
        this.eventHandler = eventHandler;
        if (eventHandler != null) {
            eventHandler.setConfig(config);
            eventHandler.setContextEngine(contextEngine);
            eventHandler.setTaskScheduler(taskScheduler);
            eventHandler.setTaskManager(taskManager);
            eventHandler.setAbilityManager(abilityManager);
        }
    }

    public Controller addTaskExecutor(
            String taskType,
            Function<TaskExecutorDependencies, TaskExecutor> taskExecutorBuilder) {
        if (taskScheduler != null && taskScheduler.getTaskExecutorRegistry() != null) {
            taskScheduler.getTaskExecutorRegistry().addTaskExecutor(taskType, taskExecutorBuilder);
        }
        return this;
    }

    public void removeTaskExecutor(String taskType) {
        if (taskScheduler != null && taskScheduler.getTaskExecutorRegistry() != null) {
            taskScheduler.getTaskExecutorRegistry().removeTaskExecutor(taskType);
        }
    }

    public TaskExecutor getTaskExecutor(String taskType, TaskExecutorDependencies dependencies) {
        if (taskScheduler == null || taskScheduler.getTaskExecutorRegistry() == null) {
            throw new IllegalStateException("getTaskExecutor() returned no value");
        }
        return taskScheduler.getTaskExecutorRegistry().getTaskExecutor(taskType, dependencies);
    }

    public void start() {
        if (eventQueue != null) {
            eventQueue.start();
            // Wire the handler into the event queue here (mirrors the vendored
            // original): setEventHandler stores it on the Java handler object but
            // the queue only picks it up at start time.
            eventQueue.setEventHandler(eventHandler);
        }
        if (taskScheduler != null) {
            taskScheduler.start();
        }
        this.started = true;
    }

    public void stop() {
        if (taskScheduler != null) {
            taskScheduler.stop();
        }
        if (eventQueue != null) {
            eventQueue.stop();
        }
        this.started = false;
    }

    /**
     * Restore the TaskManager state previously persisted into the session's
     * {@code controller} state blob (under the {@code task_manager_state} key).
     *
     * <p>The actual task-store behaviour lives in Rust ({@code AsyncTaskManager}
     * via {@code JniTaskManager.loadState}); this is the Java glue that reads the
     * checkpoint blob from the session and feeds it to the Rust store. Returns
     * {@code true} when a saved state was found and loaded.
     *
     * @param session session whose checkpoint to restore
     * @return whether a saved TaskManager state was restored
     */
    public boolean restoreTaskManagerState(AgentSessionApi session) {
        if (session == null || taskManager == null) {
            return false;
        }
        java.util.Optional<Map<String, Object>> tmState = persistedTaskManagerState(session);
        if (tmState.isEmpty()) {
            return false;
        }
        taskManager.loadState(TaskManagerState.fromMap(tmState.get()));
        return true;
    }

    /**
     * 从 session 的 {@code controller} 状态块中取出 {@code task_manager_state} 快照。
     *
     * @param session 会话
     * @return 已保存的 TaskManager 状态；缺失或类型不符时返回空
     */
    private static java.util.Optional<Map<String, Object>> persistedTaskManagerState(AgentSessionApi session) {
        Object controllerState = session.getState("controller");
        if (!(controllerState instanceof Map<?, ?> stateMap)) {
            return java.util.Optional.empty();
        }
        Object tmState = stateMap.get("task_manager_state");
        if (!(tmState instanceof Map<?, ?>)) {
            return java.util.Optional.empty();
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> tmMap = (Map<String, Object>) tmState;
        return java.util.Optional.of(tmMap);
    }

    /**
     * Snapshot the current TaskManager state into the session's {@code controller}
     * state blob (under the {@code task_manager_state} key) so it can be restored
     * by {@link #restoreTaskManagerState} on a later stream for the same session.
     *
     * <p>The snapshot itself is produced by Rust ({@code AsyncTaskManager} via
     * {@code JniTaskManager.getState}); this is the Java glue that writes it into
     * the session. Existing {@code controller} blob entries are preserved.
     *
     * @param session session to persist the TaskManager state into
     */
    public void saveTaskManagerState(AgentSessionApi session) {
        if (session == null || taskManager == null) {
            return;
        }
         {
            Map<String, Object> stateMap = new HashMap<>();
            Object existing = session.getState("controller");
            if (existing instanceof Map<?, ?> map) {
                for (Map.Entry<?, ?> entry : map.entrySet()) {
                    if (entry.getKey() instanceof String key && entry.getValue() != null) {
                        stateMap.put(key, entry.getValue());
                    }
                }
            }
            stateMap.put("task_manager_state", taskManager.getState().toMap());
            session.updateState(Map.of("controller", (Object) stateMap));
        } 
    }

    /**
     * Emit the {@code all_tasks_processed} completion chunk to the session stream
     * when no active (SUBMITTED/WORKING) tasks remain for the session.
     *
     * <p>On the Cockpit parallel-streaming path the completion signal is driven by
     * the Java {@code CockpitTaskScheduler}; this base hook exists so the app's
     * reflective {@code ControllerAccess} lookup resolves at class-load time. The
     * task-state read is served by Rust ({@code JniTaskManager.getTask}).
     *
     * @param session session to emit the completion signal to
     */
    public void emitCompletionSignalIfIdle(AgentSessionApi session) {
        if (session == null || taskManager == null) {
            return;
        }
         {
            List<Task> tasks = taskManager.getTask(TaskFilter.bySessionId(session.getSessionId()));
            boolean allDone = tasks.isEmpty() || tasks.stream().noneMatch(t ->
                    t.getStatus() == TaskStatus.SUBMITTED || t.getStatus() == TaskStatus.WORKING);
            if (!allDone) {
                return;
            }
            ControllerOutputChunk completionChunk = new ControllerOutputChunk(
                    0,
                    ControllerOutputPayload.allTasksProcessed("All tasks have been successfully processed"),
                    true);
            session.writeStream(completionChunk);
        } 
    }

    /**
     * Batch execution: collect all stream output into a single result. Mirrors
     * the original agent-core-java {@code Controller.invoke} - drives {@link
     * #stream} and reduces the chunks (dropping the {@code ALL_TASKS_PROCESSED}
     * completion marker) into a {@link ControllerOutput}.
     */
    public ControllerOutput invoke(InputEvent inputs, AgentSessionApi session) {
        List<Object> outputs = new ArrayList<>();
        Iterator<Object> it = stream(inputs, session, List.of(StreamMode.OUTPUT));
        while (it.hasNext()) {
            Object obj = it.next();
            if (obj instanceof ControllerOutputChunk chunk
                    && chunk.getControllerPayload() != null
                    && ControllerOutputPayload.ALL_TASKS_PROCESSED.equals(
                            chunk.getControllerPayload().getType())) {
                continue;
            }
            outputs.add(obj);
        }
        return new ControllerOutput(EventType.TASK_COMPLETION.getValue(), outputs);
    }

    public Iterator<Object> stream(
            InputEvent inputs,
            AgentSessionApi session,
            List<StreamMode> streamModes) {
        // Ensure started
        if (!started) {
            start();
        }

        String agentId = card != null ? card.getId() : null;
        String sessionId = session.getSessionId();

        // Restore any previously persisted TaskManager state for this session.
        restoreTaskManagerState(session);

        // Register the session so the scheduler can resolve it for task execution.
        if (taskScheduler != null) {
            taskScheduler.getSessions().put(sessionId, session);
        }

        try {
            // Subscribe to events + publish the input event (the handler creates
            // the task). The dispatch behaviour lives in Rust/ParallelEventQueue.
            if (eventQueue != null) {
                eventQueue.subscribe(agentId, sessionId);
                eventQueue.publishEvent(agentId, session, inputs);
            }
            emitCompletionSignalIfIdle(session);

            // Return an iterator that reads from the session stream and stops on
            // the all_tasks_processed completion signal.
            @SuppressWarnings("deprecation")
            Iterator<Object> sessionStream = session.streamIterator();
            return new ControllerStreamIterator(
                    sessionStream, session, agentId, sessionId, this
            );
        } catch (IllegalStateException e) {
            cleanup(agentId, sessionId, session);
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Controller runtime error: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    /**
     * Tear down a stream's subscriptions + persist TaskManager state. Called by
     * {@link ControllerStreamIterator} when the stream completes.
     */
    private void cleanup(String agentId, String sessionId, AgentSessionApi session) {
        saveTaskManagerState(session);
        if (eventQueue != null) {
            eventQueue.unsubscribe(agentId, sessionId);
        }
        if (taskScheduler != null) {
            taskScheduler.getSessions().remove(sessionId);
        }
    }

    /**
     * Wrapping iterator that reads from the session stream, detects the
     * {@code all_tasks_processed} completion signal, and runs {@link #cleanup}
     * when the stream ends.
     */
    private static final class ControllerStreamIterator implements Iterator<Object>, AutoCloseable {

        private final Iterator<Object> delegate;
        private final AgentSessionApi session;
        private final String agentId;
        private final String sessionId;
        private final Controller controller;

        private Object nextItem;
        private boolean done = false;

        ControllerStreamIterator(Iterator<Object> delegate, AgentSessionApi session,
                                 String agentId, String sessionId, Controller controller) {
            this.delegate = delegate;
            this.session = session;
            this.agentId = agentId;
            this.sessionId = sessionId;
            this.controller = controller;
        }

        @Override
        public boolean hasNext() {
            if (done) {
                return false;
            }
            if (nextItem != null) {
                return true;
            }
            return advance();
        }

        /** 从底层流取下一条；遇到完成标记或流结束时收尾并返回 {@code false}。 */
        private boolean advance() {
            while (delegate.hasNext()) {
                Object item = delegate.next();
                if (isCompletionMarker(item)) {
                    finishStream();
                    return false;
                }
                nextItem = item;
                return true;
            }
            // Stream ended naturally
            finishStream();
            return false;
        }

        /** 判断元素是否为 {@code all_tasks_processed} 完成标记。 */
        private static boolean isCompletionMarker(Object item) {
            return item instanceof ControllerOutputChunk chunk
                    && chunk.getControllerPayload() != null
                    && ControllerOutputPayload.ALL_TASKS_PROCESSED.equals(
                            chunk.getControllerPayload().getType());
        }

        @Override
        public Object next() {
            if (done || nextItem == null) {
                throw new java.util.NoSuchElementException();
            }
            Object result = nextItem;
            nextItem = null;
            return result;
        }

        private void finishStream() {
            if (!done) {
                done = true;
                controller.cleanup(agentId, sessionId, session);
            }
        }

        @Override
        public void close() {
            finishStream();
        }
    }
}
