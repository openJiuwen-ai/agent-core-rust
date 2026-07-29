/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.scheduler;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.duplexagent.base.DuplexControllerParallelSupport;
import com.openjiuwen.core.duplexagent.base.UaTurnSeqSupport;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.controller.schema.TaskCompletionEvent;
import com.openjiuwen.core.controller.schema.TaskFailedEvent;
import com.openjiuwen.core.controller.schema.TaskInteractionEvent;
import com.openjiuwen.core.controller.schema.TaskStatus;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.duplexagent.ua.SessionUaGate;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationResultPublisher;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.SessionStreamRefRegistry;

import java.util.ArrayList;
import java.util.function.Consumer;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.locks.ReentrantLock;
import com.openjiuwen.core.controller.modules.TaskScheduler;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorRegistry;
import com.openjiuwen.core.controller.modules.TaskFilter;

import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
/**
 * Task scheduler responsible for scheduling, executing, pausing, and canceling tasks.
 * <p>
 * Supports concurrent execution of multiple tasks and streaming task execution output.
 * <p>
 * Workflow:
 * <ol>
 *   <li>Periodically scan for tasks to be executed (status = SUBMITTED)</li>
 *   <li>Execute multiple tasks concurrently using platform threads</li>
 *   <li>Stream output generated during task execution</li>
 *   <li>Update task status based on output type</li>
 * </ol>
 * <p>
 * Mirrors Python's {@code TaskScheduler}.
 */
public class DuplexTaskScheduler extends TaskScheduler {

    private ControllerConfig config;
    private final TaskManager taskManager;
    private final ContextEngine contextEngine;
    private final Object abilityManager;
    private final EventQueue eventQueue;
    private final TaskExecutorRegistry taskExecutorRegistry = new TaskExecutorRegistry();
    private final Map<String, AgentSessionApi> sessions = new ConcurrentHashMap<>();
    private final Map<String, AgentSessionApi> taskSessions = new ConcurrentHashMap<>();
    private final BaseCard card;

    private volatile boolean running = false;
    private ScheduledFuture<?> schedulerFuture;
    private ScheduledExecutorService scheduler;

    /**
     * Running tasks: taskId -> RunningTaskEntry (executor + future).
     */
    private final Map<String, RunningTaskEntry> runningTasks = new ConcurrentHashMap<>();
    private final ReentrantLock lock = new ReentrantLock();
    private SessionUaGate sessionUaGate;
    private Consumer<AgentSessionApi> backgroundCompletionPinReleaser;
    /**
     * Session ids whose background-completion pin release was deferred because a foreground
     * React task was still active. Value is the number of pin releases still owed.
     */
    private final ConcurrentHashMap<String, Integer> deferredBackgroundPinReleases = new ConcurrentHashMap<>();

    /**
     * Auto-generated for codecheck compliance.
     */
    public DuplexTaskScheduler(
            ControllerConfig config,
            TaskManager taskManager,
            ContextEngine contextEngine,
            Object abilityManager,
            EventQueue eventQueue,
            BaseCard card
    ) {
        super(config, taskManager, contextEngine, abilityManager, eventQueue, card);
        this.config = config;
        this.taskManager = taskManager;
        this.contextEngine = contextEngine;
        this.abilityManager = abilityManager;
        this.eventQueue = eventQueue;
        this.card = card;
    }

    public void setSessionUaGate(SessionUaGate sessionUaGate) {
        this.sessionUaGate = sessionUaGate;
    }

    public void setBackgroundCompletionPinReleaser(Consumer<AgentSessionApi> backgroundCompletionPinReleaser) {
        this.backgroundCompletionPinReleaser = backgroundCompletionPinReleaser;
    }

    void markUaTurnSkippedIfNeeded(Task task) {
        if (!DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config)
                || sessionUaGate == null
                || task == null) {
            return;
        }
        int uaTurnSeq = UaTurnSeqSupport.resolveUaTurnSeq(task);
        if (uaTurnSeq < 0) {
            return;
        }
        sessionUaGate.markSkipped(task.getSessionId(), uaTurnSeq, "cancelled");
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public ControllerConfig getConfig() {
        return config;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setConfig(ControllerConfig config) {
        this.config = config;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public Map<String, AgentSessionApi> getSessions() {
        return sessions;
    }

    public void registerTaskSession(String taskId, AgentSessionApi session) {
        if (taskId != null && session != null) {
            taskSessions.put(taskId, session);
        }
    }

    public void unregisterTaskSession(String taskId) {
        if (taskId != null) {
            taskSessions.remove(taskId);
        }
    }

    private AgentSessionApi resolveSessionForTask(Task task) {
        AgentSessionApi taskSession = taskSessions.get(task.getTaskId());
        if (taskSession != null) {
            return taskSession;
        }
        return sessions.get(task.getSessionId());
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public TaskManager getTaskManager() {
        return taskManager;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public TaskExecutorRegistry getTaskExecutorRegistry() {
        return taskExecutorRegistry;
    }

    // ==================== Task Execution ====================

    private void handleTaskExecutionFailure(String taskId, AgentSessionApi session, String errorMessage) {
        taskManager.updateTaskStatus(taskId, TaskStatus.FAILED, errorMessage);

        ControllerOutputChunk failedChunk = new ControllerOutputChunk(
                0,
                new ControllerOutputPayload(
                        EventType.TASK_FAILED.getValue(),
                        List.of(new DataFrame.TextDataFrame(errorMessage)),
                        null
                ),
                true
        );
        DuplexControllerParallelSupport.stampTaskId(failedChunk, taskId);
        if (DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(config)) {
            DuplexControllerParallelSupport.writeStreamForTask(session, taskId, failedChunk);
        } else {
            session.writeStream(failedChunk);
        }
        publishTaskEvent(taskId, session, failedChunk);
        notifyBackgroundCompletionFailure(taskId, session, errorMessage);
    }

    private void notifyBackgroundCompletionFailure(
            String taskId,
            AgentSessionApi session,
            String errorMessage) {
        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty() || !BackgroundDelegationCompletionPayload.isBackgroundCompletionTask(tasks.get(0))) {
            return;
        }
        Task task = tasks.get(0);
        Object a2aTaskId = task.getMetadata() != null
                ? task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID)
                : null;
        if (a2aTaskId != null && !String.valueOf(a2aTaskId).isBlank()) {
            DeferredA2aHandoffSettle.fail(
                    String.valueOf(a2aTaskId),
                    new IllegalStateException(errorMessage != null ? errorMessage : "U*d failed"));
        }
        if (!(abilityManager instanceof AbilityManager manager)) {
            return;
        }
        BackgroundDelegationResultPublisher.publishFailure(manager, session, task, errorMessage);
    }

    @SuppressWarnings("resource")
    private void executeTaskWrapper(String taskId, AgentSessionApi session) {
        try {
            if (config.getTaskTimeout() != null) {
                // Execute with timeout: run on current thread, use a watchdog to interrupt
                Thread currentThread = Thread.currentThread();
                ScheduledExecutorService watchdog = new ScheduledThreadPoolExecutor(1, r -> {
                    Thread t = new Thread(r, "task-timeout-" + taskId);
                    t.setUncaughtExceptionHandler(new Thread.UncaughtExceptionHandler() {
                        @Override
                        /**
                         * Auto-generated for codecheck compliance.
                         */
                        public void uncaughtException(Thread t, Throwable e) {
                            Loggers.CONTROLLER.error("executeTaskWrapper Error,Thread {} , {}", t.getName(),e.getMessage());
                        }
                    });
                    t.setDaemon(true);
                    return t;
                });
                long timeoutMs = (long) (config.getTaskTimeout() * 1000);
                ScheduledFuture<?> timeout = watchdog.schedule(() -> {
                    Loggers.CONTROLLER.error("Task {} timed out after {} seconds", taskId, config.getTaskTimeout());
                    currentThread.interrupt();
                }, timeoutMs, TimeUnit.MILLISECONDS);
                try {
                    executeTask(taskId, session);
                } finally {
                    timeout.cancel(false);
                    watchdog.shutdown();
                }
            } else {
                executeTask(taskId, session);
            }
        } catch (Exception e) {
            if (e instanceof InterruptedException) {
                String errorMsg = "Task timeout after " + config.getTaskTimeout() + " seconds";
                Loggers.CONTROLLER.error("Task {} {}", taskId, errorMsg);
                handleTaskExecutionFailure(taskId, session, errorMsg);
                Thread.currentThread().interrupt();
            } else {
                Loggers.CONTROLLER.error("Task {} execution failed: {}", taskId, e.getMessage());
                handleTaskExecutionFailure(taskId, session, e.getMessage());
            }
        } finally {
            lock.lock();
            try {
                runningTasks.remove(taskId);
            } finally {
                lock.unlock();
            }
            releaseBackgroundCompletionPinIfNeeded(taskId, session);
            ensureSessionCompletionSignal(session.getSessionId());
        }
    }

    /**
     * Releases the background-completion pin when a background checkpoint round finishes, or
     * flushes a previously deferred release when a foreground task finishes.
     * <p>
     * Pin release is deferred while the session still has active non-background work so
     * {@code cleanupSession} cannot run mid-flight and drop an in-progress FG TA commit.
     */
    void releaseBackgroundCompletionPinIfNeeded(String taskId, AgentSessionApi session) {
        if (backgroundCompletionPinReleaser == null || session == null || taskId == null) {
            return;
        }
        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty()) {
            return;
        }
        Task task = tasks.get(0);
        String sessionId = session.getSessionId();
        if (!isBackgroundCheckpointRound(task)) {
            flushDeferredBackgroundCompletionPinsIfIdle(session, taskId);
            return;
        }
        if (hasActiveForegroundWork(sessionId, taskId)) {
            int deferred = deferredBackgroundPinReleases.merge(sessionId, 1, Integer::sum);
            Loggers.CONTROLLER.info(
                    "Deferring background completion pin release for session {} "
                            + "(foreground work still active), deferredCount={}",
                    sessionId,
                    deferred);
            return;
        }
        backgroundCompletionPinReleaser.accept(session);
    }

    private void flushDeferredBackgroundCompletionPinsIfIdle(AgentSessionApi session, String finishingTaskId) {
        String sessionId = session.getSessionId();
        Integer pending = deferredBackgroundPinReleases.get(sessionId);
        if (pending == null || pending <= 0) {
            return;
        }
        if (hasActiveForegroundWork(sessionId, finishingTaskId)) {
            return;
        }
        Integer owed = deferredBackgroundPinReleases.remove(sessionId);
        if (owed == null || owed <= 0) {
            return;
        }
        Loggers.CONTROLLER.info(
                "Releasing {} deferred background completion pin(s) for session {}",
                owed,
                sessionId);
        for (int i = 0; i < owed; i++) {
            backgroundCompletionPinReleaser.accept(session);
        }
    }

    /**
     * True when the session still has a non-background React task that is submitted, working,
     * or currently executing on a scheduler thread (excluding {@code excludingTaskId}).
     */
    boolean hasActiveForegroundWork(String sessionId, String excludingTaskId) {
        if (sessionId == null || sessionId.isBlank()) {
            return false;
        }
        lock.lock();
        try {
            for (Map.Entry<String, RunningTaskEntry> entry : runningTasks.entrySet()) {
                if (excludingTaskId != null && excludingTaskId.equals(entry.getKey())) {
                    continue;
                }
                if (!sessionId.equals(entry.getValue().getSessionId())) {
                    continue;
                }
                List<Task> running = taskManager.getTask(TaskFilter.byTaskId(entry.getKey()));
                if (running.isEmpty() || !isBackgroundCheckpointRound(running.get(0))) {
                    return true;
                }
            }
        } finally {
            lock.unlock();
        }
        List<Task> sessionTasks = taskManager.getTask(TaskFilter.bySessionId(sessionId));
        for (Task candidate : sessionTasks) {
            if (excludingTaskId != null && excludingTaskId.equals(candidate.getTaskId())) {
                continue;
            }
            if (isBackgroundCheckpointRound(candidate)) {
                continue;
            }
            TaskStatus status = candidate.getStatus();
            if (status == TaskStatus.SUBMITTED || status == TaskStatus.WORKING) {
                return true;
            }
        }
        return false;
    }

    /** Clears deferred pin-release accounting when a session is torn down. */
    public void clearDeferredBackgroundPinReleases(String sessionId) {
        if (sessionId == null || sessionId.isBlank()) {
            return;
        }
        deferredBackgroundPinReleases.remove(sessionId);
    }

    /**
     * Background react rounds that must {@code preRun}/{@code postRun} so synthetic progress UA
     * pairs are persisted to the session checkpointer (delegate resume can see them).
     */
    static boolean isBackgroundCheckpointRound(Task task) {
        return BackgroundDelegationCompletionPayload.isBackgroundCompletionTask(task)
                || RemoteDelegationProgressPayload.isRemoteDelegationProgressTask(task)
                || McpAsyncTaskProgressPayload.isMcpAsyncTaskProgressTask(task);
    }

    private void executeTask(String taskId, AgentSessionApi session) {
        DuplexControllerParallelSupport.setCurrentTask(session, taskId);
        try {
            executeTaskBody(taskId, session);
        } finally {
            DuplexControllerParallelSupport.clearCurrentTask(session);
        }
    }

    private void executeTaskBody(String taskId, AgentSessionApi session) {
        // 1. Get task object
        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty()) {
            Loggers.CONTROLLER.error("Task {} not found", taskId);
            throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_TASK_EXECUTION_ERROR,
                    "error_msg", "task " + taskId + " not found");
        }
        Task task = tasks.get(0);
        Loggers.CONTROLLER.info("Executing task {} (type: {})", taskId, task.getTaskType());

        boolean checkpointRound = isBackgroundCheckpointRound(task);
        if (checkpointRound) {
            session.resetRunState();
            session.preRun(Map.of());
        }
        try {
            executeTaskBodyCore(taskId, session, task);
        } finally {
            if (checkpointRound) {
                postRunBackgroundCheckpoint(session);
            }
        }
    }

    /**
     * Background U*d {@code postRun} must not close a sticky peer A2A stream's emitter. Prefer
     * {@link TaskScopedAgentSessionApi} deferred close; for plain sessions skip emitter close while
     * sibling stream refs are still held under the same sessionId.
     */
    private void postRunBackgroundCheckpoint(AgentSessionApi session) {
        if (session instanceof TaskScopedAgentSessionApi) {
            session.postRun();
            return;
        }
        if (session != null
                && DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(config)
                && SessionStreamRefRegistry.getRefCount(session.getSessionId()) > 0) {
            Loggers.CONTROLLER.info(
                    "Skipping plain-session background postRun emitter-close sessionId={}, refs={}",
                    session.getSessionId(),
                    SessionStreamRefRegistry.getRefCount(session.getSessionId()));
            if (session.getInner() != null && session.getInner().checkpointerTyped() != null) {
                session.getInner().checkpointerTyped().postAgentExecute(session.getInner());
            }
            return;
        }
        session.postRun();
    }

    private void executeTaskBodyCore(String taskId, AgentSessionApi session, Task task) {
        // 2. Create TaskExecutor
        TaskExecutorDependencies dependencies = new TaskExecutorDependencies(
                config, abilityManager, contextEngine, taskManager, eventQueue
        );
        TaskExecutor executor = taskExecutorRegistry.getTaskExecutor(task.getTaskType(), dependencies);

        // Update running task entry with executor
        lock.lock();
        try {
            RunningTaskEntry entry = runningTasks.get(taskId);
            if (entry != null) {
                entry.setExecutor(executor);
            }
        } finally {
            lock.unlock();
        }

        // 3. Update task status to WORKING
        taskManager.updateTaskStatus(taskId, TaskStatus.WORKING);

        // 4. Execute task and stream output
        Iterator<ControllerOutputChunk> chunks = executor.executeAbility(taskId, session);
        while (chunks.hasNext()) {
            ControllerOutputChunk chunk = chunks.next();

            DuplexControllerParallelSupport.stampTaskId(chunk, taskId);

            // Check output type
            if (chunk.getControllerPayload() != null && chunk.getControllerPayload().getType() != null) {
                String payloadType = chunk.getControllerPayload().getType();

                if (EventType.TASK_COMPLETION.getValue().equals(payloadType)) {
                    Loggers.CONTROLLER.info("Task {} completed", taskId);
                    taskManager.updateTaskStatus(taskId, TaskStatus.COMPLETED);
                    // Publish the lifecycle event BEFORE streaming the terminal chunk:
                    // the HTTP stream consumer drains the chunk concurrently and, on
                    // seeing the terminal payload, runs DuplexController cleanup which
                    // removeTask's the task and unsubscribes the event topic. Publishing
                    // first keeps the task present for publishTaskEvent's getTask and the
                    // subscription live for dispatch, so the event is not dropped to a
                    // cleanup race (symptoms: "Task ... not found in TaskManager" and
                    // "No subscription for topic ... event dropped").
                    publishTaskEventSafely(taskId, session, chunk);
                    writeTaskStream(session, taskId, chunk);
                    break;
                } else if (EventType.TASK_INTERACTION.getValue().equals(payloadType)) {
                    Loggers.CONTROLLER.info("Task {} requires interaction", taskId);
                    taskManager.updateTaskStatus(taskId, TaskStatus.INPUT_REQUIRED);
                    publishTaskEventSafely(taskId, session, chunk);
                    writeTaskStream(session, taskId, chunk);
                    break;
                } else if (EventType.TASK_FAILED.getValue().equals(payloadType)) {
                    Loggers.CONTROLLER.error("Task {} failed", taskId);
                    taskManager.updateTaskStatus(taskId, TaskStatus.FAILED);
                    publishTaskEventSafely(taskId, session, chunk);
                    writeTaskStream(session, taskId, chunk);
                    break;
                }
                // "processing" -> continue
            }

            // Write non-terminal chunks to the session stream.
            writeTaskStream(session, taskId, chunk);
        }
    }

    private void writeTaskStream(AgentSessionApi session, String taskId, ControllerOutputChunk chunk) {
        if (DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(config)) {
            DuplexControllerParallelSupport.writeStreamForTask(session, taskId, chunk);
            return;
        }
        session.writeStream(chunk);
    }

    // ==================== Completion Signal ====================

    private boolean areAllTasksCompleted(String sessionId) {
        try {
            List<Task> sessionTasks = taskManager.getTask(
                    TaskFilter.bySessionId(sessionId)
            );
            if (sessionTasks.isEmpty()) {
                Loggers.CONTROLLER.warning("No tasks found for session {}", sessionId);
                return true;
            }
            for (Task t : sessionTasks) {
                if (t.getStatus() == TaskStatus.SUBMITTED || t.getStatus() == TaskStatus.WORKING) {
                    return false;
                }
            }
            Loggers.CONTROLLER.info("No active tasks for session {}", sessionId);
            return true;
        } catch (Exception e) {
            Loggers.CONTROLLER.error("Error checking task completion status: {}", e.getMessage());
            return false;
        }
    }

    private void ensureSessionCompletionSignal(String sessionId) {
        try {
            if (DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(config)) {
                Loggers.CONTROLLER.debug(
                        "Skipping session-level completion signal for session {} in parallel mode",
                        sessionId);
                return;
            }
            if (!areAllTasksCompleted(sessionId)) {
                Loggers.CONTROLLER.info("Not all tasks completed, continue");
                return;
            }
            Loggers.CONTROLLER.info("All tasks completed for session {}, sending completion signal", sessionId);

            AgentSessionApi session = sessions.get(sessionId);
            if (session == null) {
                Loggers.CONTROLLER.warning("Session {} not found, cannot send completion signal", sessionId);
                return;
            }

            ControllerOutputChunk completionChunk = new ControllerOutputChunk(
                    0,
                    ControllerOutputPayload.allTasksProcessed(
                            "All tasks have been successfully processed"
                    ),
                    true
            );
            session.writeStream(completionChunk);
            Loggers.CONTROLLER.info("Completion signal sent for session {}", sessionId);
        } catch (Exception e) {
            Loggers.CONTROLLER.error("Unexpected error in ensureSessionCompletionSignal: {}", e.getMessage());
        }
    }

    // ==================== Event Publishing ====================

    /**
     * Publish a task lifecycle event defensively. Event publication runs before
     * the terminal chunk is streamed (see {@link #executeTaskBody}); a handler
     * exception or any publication failure must not prevent the chunk from being
     * streamed, so the reply still reaches the user. The failure is logged and
     * swallowed.
     */
    private void publishTaskEventSafely(String taskId, AgentSessionApi session, ControllerOutputChunk chunk) {
        try {
            publishTaskEvent(taskId, session, chunk);
        } catch (Exception e) {
            Loggers.CONTROLLER.error("Failed to publish task event for {}: {}", taskId, e.getMessage());
        }
    }

    private void publishTaskEvent(String taskId, AgentSessionApi session, ControllerOutputChunk chunk) {
        if (chunk.getControllerPayload() == null || chunk.getControllerPayload().getType() == null) {
            Loggers.CONTROLLER.error("Invalid chunk for task {}: missing payload or type", taskId);
            return;
        }

        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty()) {
            Loggers.CONTROLLER.error("Task {} not found in TaskManager", taskId);
            return;
        }
        Task task = tasks.get(0);
        String payloadType = chunk.getControllerPayload().getType();
        List<DataFrame> payloadData = chunk.getControllerPayload().getData() != null
                ? chunk.getControllerPayload().getData() : List.of();

        Map<String, Object> payloadMetadata = chunk.getControllerPayload().getMetadata() != null
                ? new java.util.LinkedHashMap<>(chunk.getControllerPayload().getMetadata())
                : Map.of();

        com.openjiuwen.core.controller.schema.Event event;
        if (EventType.TASK_COMPLETION.getValue().equals(payloadType)) {
            TaskCompletionEvent completionEvent = new TaskCompletionEvent(payloadData, task);
            completionEvent.setMetadata(payloadMetadata);
            event = completionEvent;
        } else if (EventType.TASK_INTERACTION.getValue().equals(payloadType)) {
            TaskInteractionEvent interactionEvent = new TaskInteractionEvent(payloadData, task);
            interactionEvent.setMetadata(payloadMetadata);
            event = interactionEvent;
        } else if (EventType.TASK_FAILED.getValue().equals(payloadType)) {
            String errorMsg = "Unknown error";
            if (!payloadData.isEmpty() && payloadData.get(0) instanceof DataFrame.TextDataFrame tdf) {
                errorMsg = tdf.text();
            }
            task.setErrorMessage(errorMsg);
            event = new TaskFailedEvent(errorMsg, task);
        } else {
            Loggers.CONTROLLER.error("Unsupported payload type: {}", payloadType);
            return;
        }

        eventQueue.publishEvent(card.getId(), session, event);
        Loggers.CONTROLLER.info("Published {} for task {}", payloadType, taskId);
    }

    // ==================== Pause / Cancel ====================

    /**
     * Pause a running task.
     *
     * @param taskId task ID
     * @return whether pause succeeded
     */
    public boolean pauseTask(String taskId) {
        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty()) {
            Loggers.CONTROLLER.error("Task {} not found in TaskManager", taskId);
            return false;
        }
        Task task = tasks.get(0);

        AgentSessionApi session = sessions.get(task.getSessionId());
        if (session == null) {
            Loggers.CONTROLLER.error("Session {} not found for task {}", task.getSessionId(), taskId);
            return false;
        }

        RunningTaskEntry entry;
        lock.lock();
        try {
            entry = runningTasks.get(taskId);
            if (entry == null) {
                Loggers.CONTROLLER.warning("Task {} is not running, cannot pause", taskId);
                return false;
            }
        } finally {
            lock.unlock();
        }

        TaskExecutor executor = entry.getExecutor();
        if (executor != null) {
            try {
                TaskExecutor.PauseCheckResult checkResult = executor.canPause(taskId, session);
                if (!checkResult.canPause()) {
                    Loggers.CONTROLLER.warning("Task {} cannot be paused, reason: {}", taskId, checkResult.reason());
                    return false;
                }
                executor.pause(taskId, session);
            } catch (Exception e) {
                Loggers.CONTROLLER.error("Error pausing task {}: {}", taskId, e.getMessage());
                return false;
            }
        }

        // Cancel the thread
        lock.lock();
        try {
            entry = runningTasks.get(taskId);
            if (entry == null) {
                Loggers.CONTROLLER.warning("Task {} was already removed during pause operation", taskId);
                return false;
            }
            Thread taskThread = entry.getTaskThread();
            if (taskThread != null && taskThread.isAlive()) {
                taskThread.interrupt();
            }
        } finally {
            lock.unlock();
        }

        taskManager.updateTaskStatus(taskId, TaskStatus.PAUSED);
        Loggers.CONTROLLER.info("Task {} paused successfully", taskId);
        return true;
    }

    /**
     * Cancel a running task.
     *
     * @param taskId task ID
     * @return whether cancel succeeded
     */
    public boolean cancelTask(String taskId) {
        List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
        if (tasks.isEmpty()) {
            Loggers.CONTROLLER.error("Task {} not found in TaskManager", taskId);
            return false;
        }
        Task task = tasks.get(0);

        AgentSessionApi session = sessions.get(task.getSessionId());
        if (session == null) {
            Loggers.CONTROLLER.error("Session {} not found for task {}", task.getSessionId(), taskId);
            return false;
        }

        RunningTaskEntry entry;
        lock.lock();
        try {
            entry = runningTasks.get(taskId);
            if (entry == null) {
                Loggers.CONTROLLER.warning("Task {} is not running, cannot cancel", taskId);
                return false;
            }
        } finally {
            lock.unlock();
        }

        TaskExecutor executor = entry.getExecutor();
        if (executor != null) {
            try {
                TaskExecutor.CancelCheckResult checkResult = executor.canCancel(taskId, session);
                if (!checkResult.canCancel()) {
                    Loggers.CONTROLLER.warning("Task {} cannot be cancelled: {}", taskId, checkResult.reason());
                    return false;
                }
                executor.cancel(taskId, session);
            } catch (Exception e) {
                Loggers.CONTROLLER.error("Error cancelling task {}: {}", taskId, e.getMessage());
                return false;
            }
        }

        lock.lock();
        try {
            entry = runningTasks.get(taskId);
            if (entry == null) {
                Loggers.CONTROLLER.warning("Task {} was already removed during cancel operation", taskId);
                return false;
            }
            Thread taskThread = entry.getTaskThread();
            if (taskThread != null && taskThread.isAlive()) {
                taskThread.interrupt();
            }
        } finally {
            lock.unlock();
        }

        taskManager.updateTaskStatus(taskId, TaskStatus.CANCELED);
        markUaTurnSkippedIfNeeded(task);
        Loggers.CONTROLLER.info("Task {} cancelled successfully", taskId);
        return true;
    }

    // ==================== Schedule Loop ====================

    private boolean isGlobalConcurrencyLimitReached() {
        int limit = config.getMaxConcurrentTasks();
        return limit > 0 && runningTasks.size() >= limit;
    }

    private boolean hasRunningTaskForSession(String sessionId) {
        for (RunningTaskEntry entry : runningTasks.values()) {
            if (sessionId.equals(entry.getSessionId())) {
                return true;
            }
        }
        return false;
    }

    private boolean mustWaitForSessionSlot(String sessionId) {
        return !DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(config)
                && hasRunningTaskForSession(sessionId);
    }

    private void scheduleLoop() {
        if (!running) {
            return;
        }
        try {
            List<Task> submittedTasks = taskManager.getTask(
                    TaskFilter.builder().status(TaskStatus.SUBMITTED).build()
            );

            for (Task task : submittedTasks) {
                AgentSessionApi session = resolveSessionForTask(task);
                if (session == null) {
                    Loggers.CONTROLLER.warning("Task {} session {} not found, skipping",
                            task.getTaskId(), task.getSessionId());
                    continue;
                }

                lock.lock();
                try {
                    if (isGlobalConcurrencyLimitReached()) {
                        Loggers.CONTROLLER.warning(
                                "Reached max concurrent tasks limit ({}), waiting for next schedule",
                                config.getMaxConcurrentTasks());
                        break;
                    }
                    if (runningTasks.containsKey(task.getTaskId())) {
                        continue;
                    }
                    if (mustWaitForSessionSlot(task.getSessionId())) {
                        Loggers.CONTROLLER.warning(
                                "Session {} already has a running task, task {} waits (allowParallelSessionQueries=false)",
                                task.getSessionId(),
                                task.getTaskId());
                        continue;
                    }

                    String taskId = task.getTaskId();
                    String sessionId = task.getSessionId();
                    Thread taskThread = new Thread(() -> executeTaskWrapper(taskId, session), "task-" + taskId);
                    taskThread.setDaemon(true);
                    taskThread.start();

                    runningTasks.put(taskId, new RunningTaskEntry(null, taskThread, sessionId));
                } finally {
                    lock.unlock();
                }

                Loggers.CONTROLLER.info("Task {} ({}) started", task.getTaskId(), task.getTaskType());
            }
        } catch (Exception e) {
            Loggers.CONTROLLER.error("Error in schedule loop: {}", e.getMessage());
        }
    }

    // ==================== Start / Stop ====================

    /**
     * Start task scheduler.
     */
    public void start() {
        if (running) {
            Loggers.CONTROLLER.warning("TaskScheduler is already running");
            return;
        }
        running = true;
        scheduler = new ScheduledThreadPoolExecutor(1, r -> {
            Thread t = new Thread(r, "task-scheduler");
            t.setUncaughtExceptionHandler(new Thread.UncaughtExceptionHandler() {
                @Override
                /**
                 * Auto-generated for codecheck compliance.
                 */
                public void uncaughtException(Thread t, Throwable e) {
                    Loggers.CONTROLLER.error("start Error,Thread {} , {}", t.getName(),e.getMessage());
                }
            });
            t.setDaemon(true);
            return t;
        });
        long intervalMs = (long) (config.getScheduleInterval() * 1000);
        schedulerFuture = scheduler.scheduleWithFixedDelay(
                this::scheduleLoop,
                0,
                intervalMs,
                TimeUnit.MILLISECONDS
        );
        Loggers.CONTROLLER.info("TaskScheduler started");
    }

    /**
     * Stop task scheduler.
     */
    public void stop() {
        if (!running) {
            Loggers.CONTROLLER.warning("TaskScheduler is not running");
            return;
        }
        running = false;

        // Cancel all running tasks
        lock.lock();
        try {
            for (Map.Entry<String, RunningTaskEntry> e : runningTasks.entrySet()) {
                Thread t = e.getValue().getTaskThread();
                if (t != null && t.isAlive()) {
                    t.interrupt();
                    Loggers.CONTROLLER.info("Cancelled task {}", e.getKey());
                }
            }
        } finally {
            lock.unlock();
        }

        if (schedulerFuture != null) {
            schedulerFuture.cancel(true);
        }
        if (scheduler != null) {
            scheduler.shutdown();
            try {
                if (!scheduler.awaitTermination(5, TimeUnit.SECONDS)) {
                    scheduler.shutdownNow();
                }
            } catch (InterruptedException ex) {
                scheduler.shutdownNow();
                Thread.currentThread().interrupt();
            }
        }

        // Wait for running tasks
        List<Thread> threads;
        lock.lock();
        try {
            threads = new ArrayList<>();
            for (RunningTaskEntry entry : runningTasks.values()) {
                if (entry.getTaskThread() != null) {
                    threads.add(entry.getTaskThread());
                }
            }
        } finally {
            lock.unlock();
        }

        for (Thread t : threads) {
            try {
                t.join(5000);
            } catch (InterruptedException ex) {
                Thread.currentThread().interrupt();
            }
        }

        lock.lock();
        try {
            runningTasks.clear();
        } finally {
            lock.unlock();
        }

        Loggers.CONTROLLER.info("TaskScheduler stopped");
    }

    // ==================== Inner class ====================

    /**
     * Tracks a running task's executor and thread.
     */
    private static class RunningTaskEntry {
        private volatile TaskExecutor executor;
        private final Thread taskThread;
        private final String sessionId;

        RunningTaskEntry(TaskExecutor executor, Thread taskThread, String sessionId) {
            this.executor = executor;
            this.taskThread = taskThread;
            this.sessionId = sessionId;
        }

        TaskExecutor getExecutor() {
            return executor;
        }

        void setExecutor(TaskExecutor executor) {
            this.executor = executor;
        }

        Thread getTaskThread() {
            return taskThread;
        }

        String getSessionId() {
            return sessionId;
        }
    }
}


