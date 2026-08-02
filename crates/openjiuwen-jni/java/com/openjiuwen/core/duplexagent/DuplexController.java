/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.controller.ControllerConfig;

import com.openjiuwen.core.controller.ControllerAccess;

import com.openjiuwen.core.controller.Controller;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.SessionSharedBufferLock;
import com.openjiuwen.core.duplexagent.scheduler.DuplexTaskScheduler;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.duplexagent.scheduler.ParallelEventQueue;
import com.openjiuwen.core.duplexagent.scheduler.RoutingEventHandler;
import com.openjiuwen.core.controller.modules.TaskFilter;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskScheduler;
import com.openjiuwen.core.duplexagent.matcher.MatcherRegistry;
import com.openjiuwen.core.duplexagent.matcher.TaskMatcher;
import com.openjiuwen.core.duplexagent.ua.NoOpUaCommitListener;
import com.openjiuwen.core.duplexagent.ua.SessionUaGate;
import com.openjiuwen.core.duplexagent.ua.UaCommitListener;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.SessionStreamRefRegistry;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.delegation.InFlightDelegationRegistry;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.UUID;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexControllerParallelSupport;

/**
 * Duplex {@link Controller} with {@link MatcherRegistry} registration APIs and
 * parallel same-session streaming support.
 */
public class DuplexController extends Controller implements DuplexControllerApi {

    private final MatcherRegistry matcherRegistry = new MatcherRegistry();
    private final SessionUaGate sessionUaGate = new SessionUaGate();
    private UaCommitListener uaCommitListener = new NoOpUaCommitListener();

    public MatcherRegistry getMatcherRegistry() {
        return matcherRegistry;
    }

    public DuplexController addMatcher(TaskMatcher matcher) {
        matcherRegistry.registerMatcher(matcher);
        return this;
    }

    public DuplexController addMatcher(TaskMatcher matcher, int priority) {
        matcherRegistry.registerMatcher(matcher, priority);
        return this;
    }

    public DuplexController removeMatcher(String matcherId) {
        matcherRegistry.removeMatcher(matcherId);
        return this;
    }

    @Override
    public void init(
            BaseCard card,
            ControllerConfig config,
            Object abilityManager,
            ContextEngine contextEngine) {
        TaskManager taskManager = new TaskManager(config);
        ParallelEventQueue eventQueue = new ParallelEventQueue(config);
        DuplexTaskScheduler taskScheduler = new DuplexTaskScheduler(
                config, taskManager, contextEngine, abilityManager, eventQueue, card);
        ControllerAccess.initParallelComponents(
                this, card, config, abilityManager, contextEngine, taskManager, eventQueue, taskScheduler);
        taskScheduler.setSessionUaGate(sessionUaGate);
        taskScheduler.setBackgroundCompletionPinReleaser(this::releaseBackgroundCompletionPin);
    }

    public SessionUaGate getSessionUaGate() {
        return sessionUaGate;
    }

    public UaCommitListener getUaCommitListener() {
        return uaCommitListener;
    }

    /**
     * Wires UA atomicity on {@link ReactLoop} and {@link RoutingEventHandler} from config.
     */
    public void wireUaAtomicity(ReactLoop reactLoop) {
        ControllerConfig config = ControllerAccess.config(this);
        uaCommitListener = DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config)
                ? new com.openjiuwen.core.duplexagent.ua.UaGateListener(sessionUaGate, config)
                : new NoOpUaCommitListener();
        if (reactLoop != null) {
            reactLoop.configureUaAtomicity(
                    DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config),
                    uaCommitListener);
        }
        DuplexControllerUaSupport.wireCheckpointPersist(config);
        DuplexControllerUaSupport.wireUaAtomicityToRoutingHandler(this, sessionUaGate, uaCommitListener);
    }

    /**
     * Publishes a synthetic {@link InputEvent} to run a background-delegation completion react round.
     */
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        publishBackgroundDelegationComplete(session, payload, BackgroundCompletionQueryFormatter.DEFAULT);
    }

    /**
     * Publishes a synthetic {@link InputEvent} to run a background-delegation completion react round.
     */
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter queryFormatter) {
        if (session == null || payload == null) {
            return;
        }
        if (!ControllerAccess.started(this)) {
            start();
            Loggers.CONTROLLER.info("Controller auto-started for background delegation completion");
        }
        String agentId = ControllerAccess.card(this).getId();
        InputEvent event = BackgroundDelegationCompletionPayload.toInputEvent(payload, queryFormatter);
        prepareBackgroundDelegationDelivery(agentId, session);
        ControllerAccess.eventQueue(this).publishEvent(agentId, session, event);
    }

    /**
 * Publishes a synthetic {@link InputEvent} to run a remote-delegation progress react round
 * (ui-agent async MCP progress via A2A).
     */
    public void publishRemoteDelegationProgress(
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        if (session == null || payload == null) {
            return;
        }
        if (!ControllerAccess.started(this)) {
            start();
            Loggers.CONTROLLER.info("Controller auto-started for remote delegation progress");
        }
        String agentId = ControllerAccess.card(this).getId();
        InputEvent event = RemoteDelegationProgressPayload.toInputEvent(payload);
        prepareBackgroundDelegationDelivery(agentId, session);
        ControllerAccess.eventQueue(this).publishEvent(agentId, session, event);
    }

    /**
     * Publishes a synthetic {@link InputEvent} to run an MCP async task progress react round
     * on the DA delegate session before A2A handoff settles to SA.
     */
    public void publishMcpAsyncTaskProgress(
            AgentSessionApi session,
            McpAsyncTaskProgressPayload payload) {
        if (session == null || payload == null) {
            return;
        }
        if (!ControllerAccess.started(this)) {
            start();
            Loggers.CONTROLLER.info("Controller auto-started for MCP async task progress");
        }
        String agentId = ControllerAccess.card(this).getId();
        InputEvent event = McpAsyncTaskProgressPayload.toInputEvent(payload);
        prepareBackgroundDelegationDelivery(agentId, session);
        ControllerAccess.eventQueue(this).publishEvent(agentId, session, event);
    }

    /**
     * Re-arms session delivery after the user chat stream has closed: pin stream refs,
     * restore event-queue subscriptions, and re-register the session with the scheduler.
     */
    private void prepareBackgroundDelegationDelivery(String agentId, AgentSessionApi session) {
        pinBackgroundCompletionSession(session);
        String sessionId = session.getSessionId();
        EventQueue eventQueue = ControllerAccess.eventQueue(this);
        if (eventQueue instanceof ParallelEventQueue parallelEventQueue) {
            parallelEventQueue.ensureSubscribed(agentId, sessionId);
        } else {
            eventQueue.subscribe(agentId, sessionId);
        }
        ControllerAccess.taskScheduler(this).getSessions().putIfAbsent(sessionId, session);
    }

    /**
     * Pins the session while a background-delegation completion task is pending so the last user
     * SSE closing does not {@link #cleanupSession} before the scheduler runs it.
     * <p>
     * The pin is released only after that completion round finishes <em>and</em> the session has no
     * remaining active foreground React work (see {@link DuplexTaskScheduler}).
     */
    void pinBackgroundCompletionSession(AgentSessionApi session) {
        if (session == null
                || !DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(ControllerAccess.config(this))) {
            return;
        }
        String sessionId = session.getSessionId();
        SessionStreamRefRegistry.acquire(sessionId);
        Loggers.CONTROLLER.info(
                "Pinned session {} for background delegation completion, {} stream refs held",
                sessionId,
                SessionStreamRefRegistry.getRefCount(sessionId));
    }

    /**
     * Releases the pin taken in {@link #pinBackgroundCompletionSession}; may trigger session cleanup
     * when this was the last stream ref. Callers that finish a U* round while FG work is still
     * active should defer this via {@link DuplexTaskScheduler}.
     */
    void releaseBackgroundCompletionPin(AgentSessionApi session) {
        if (session == null
                || !DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(ControllerAccess.config(this))) {
            return;
        }
        String agentId = ControllerAccess.card(this).getId();
        String sessionId = session.getSessionId();
        releaseStreamRef(agentId, sessionId, session, null);
        Loggers.CONTROLLER.info(
                "Released background delegation completion pin for session {}, {} stream refs remaining",
                sessionId,
                SessionStreamRefRegistry.getRefCount(sessionId));
    }

    @Override
    public void setEventHandler(EventHandler eventHandler) {
        if (eventHandler instanceof RoutingEventHandler routingHandler) {
            routingHandler.setMatcherRegistry(matcherRegistry);
        }
        super.setEventHandler(eventHandler);
        DuplexControllerUaSupport.wireUaAtomicityToRoutingHandler(this, sessionUaGate, uaCommitListener);
    }

    @Override
    public Iterator<Object> stream(
            InputEvent inputs,
            AgentSessionApi session,
            List<StreamMode> streamModes) {
        if (!DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(ControllerAccess.config(this))) {
            return super.stream(inputs, session, streamModes);
        }
        return streamParallel(inputs, session);
    }

    private Iterator<Object> streamParallel(InputEvent inputs, AgentSessionApi session) {
        if (!ControllerAccess.started(this)) {
            start();
            Loggers.CONTROLLER.info("Controller auto-started");
        }

        String agentId = ControllerAccess.card(this).getId();
        String sessionId = session.getSessionId();
        EventQueue eventQueue = ControllerAccess.eventQueue(this);
        TaskScheduler taskScheduler = ControllerAccess.taskScheduler(this);

        boolean stateRestored = DuplexControllerUaSupport.restoreTaskManagerAndUaGate(this, session);
        if (!stateRestored) {
            Loggers.CONTROLLER.info("Starting with clean TaskManager state for session {}", sessionId);
        }

        taskScheduler.getSessions().put(sessionId, session);

        String streamTaskId = null;
        boolean streamRefAcquired = false;
        try {
            eventQueue.subscribe(agentId, sessionId);

            SessionStreamRefRegistry.acquire(sessionId);
            streamRefAcquired = true;
            streamTaskId = UUID.randomUUID().toString();
            if (inputs.getMetadata() == null) {
                inputs.setMetadata(new HashMap<>());
            }
            inputs.getMetadata().put(DuplexControllerParallelSupport.STREAM_TASK_ID_METADATA_KEY, streamTaskId);
            DuplexControllerParallelSupport.bindStreamTaskWriter(session, streamTaskId);
            if (taskScheduler instanceof DuplexTaskScheduler duplexScheduler) {
                duplexScheduler.registerTaskSession(streamTaskId, session);
            }

            eventQueue.publishEvent(agentId, session, inputs);

            @SuppressWarnings("deprecation")
            Iterator<Object> sessionStream = session.streamIterator();
            return new ParallelControllerStreamIterator(
                    sessionStream, session, agentId, sessionId, this, streamTaskId);
        } catch (RuntimeException e) {
            abortStreamStartup(agentId, sessionId, session, streamTaskId, streamRefAcquired);
            throw e;
        } catch (Exception e) {
            abortStreamStartup(agentId, sessionId, session, streamTaskId, streamRefAcquired);
            Loggers.CONTROLLER.error("Controller runtime error: {}", e.getMessage());
            throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", e.getMessage());
        }
    }

    private void abortStreamStartup(
            String agentId,
            String sessionId,
            AgentSessionApi session,
            String taskId,
            boolean streamRefAcquired) {
        if (streamRefAcquired) {
            releaseStreamRef(agentId, sessionId, session, taskId);
            return;
        }
        DuplexControllerParallelSupport.unbindStreamTaskWriter(session, taskId);
        if (taskId != null && ControllerAccess.taskScheduler(this) instanceof DuplexTaskScheduler duplexScheduler) {
            duplexScheduler.unregisterTaskSession(taskId);
        }
        ControllerAccess.eventQueue(this).unsubscribe(agentId, sessionId);
    }

    void releaseStreamRef(String agentId, String sessionId, AgentSessionApi session, String taskId) {
        DuplexControllerParallelSupport.unbindStreamTaskWriter(session, taskId);
        if (taskId != null && ControllerAccess.taskScheduler(this) instanceof DuplexTaskScheduler duplexScheduler) {
            duplexScheduler.unregisterTaskSession(taskId);
        }

        int remaining = SessionStreamRefRegistry.release(sessionId);
        if (remaining <= 0) {
            cleanupSession(agentId, sessionId, session);
            return;
        }
        cleanupTask(agentId, sessionId, session, taskId);
    }

    private void cleanupTask(String agentId, String sessionId, AgentSessionApi session, String taskId) {
        if (taskId != null) {
            ControllerAccess.taskManager(this).removeTask(TaskFilter.byTaskId(taskId));
        }
        DuplexControllerUaSupport.saveTaskManagerStateWithUaGate(this, session);
        ControllerAccess.eventQueue(this).unsubscribe(agentId, sessionId);
        flushCheckpointIfIdle(session);
        Loggers.CONTROLLER.info(
                "Task {} stream released for session {}, {} scheduler sessions remaining",
                taskId,
                sessionId,
                ControllerAccess.taskScheduler(this).getSessions().size());
    }

    private void cleanupSession(String agentId, String sessionId, AgentSessionApi session) {
        ControllerAccess.taskManager(this).removeTask(TaskFilter.bySessionId(sessionId));
        DuplexControllerUaSupport.saveTaskManagerStateWithUaGate(this, session);
        ControllerAccess.eventQueue(this).unsubscribe(agentId, sessionId);
        TaskScheduler scheduler = ControllerAccess.taskScheduler(this);
        scheduler.getSessions().remove(sessionId);
        if (scheduler instanceof DuplexTaskScheduler duplexScheduler) {
            duplexScheduler.clearDeferredBackgroundPinReleases(sessionId);
        }
        sessionUaGate.removeSession(sessionId);
        SessionSharedBufferLock.removeSession(sessionId);
        InFlightDelegationRegistry.clearLiveSession(sessionId);
        flushCheckpointIfIdle(session);
        Loggers.CONTROLLER.info("Session {} completed, {} active sessions remaining",
                sessionId, scheduler.getSessions().size());
    }

    private void flushCheckpointIfIdle(AgentSessionApi session) {
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.flushCheckpointIfIdle();
        }
    }

    private static final class ParallelControllerStreamIterator implements Iterator<Object>, AutoCloseable {

        private final Iterator<Object> delegate;
        private final AgentSessionApi session;
        private final String agentId;
        private final String sessionId;
        private final DuplexController controller;
        private final String streamTaskId;

        private Object nextItem;
        private boolean done = false;
        private boolean finishAfterNext = false;

        ParallelControllerStreamIterator(
                Iterator<Object> delegate,
                AgentSessionApi session,
                String agentId,
                String sessionId,
                DuplexController controller,
                String streamTaskId) {
            this.delegate = delegate;
            this.session = session;
            this.agentId = agentId;
            this.sessionId = sessionId;
            this.controller = controller;
            this.streamTaskId = streamTaskId;
        }

        @Override
        public boolean hasNext() {
            if (done) {
                return false;
            }
            if (nextItem != null) {
                return true;
            }
            while (delegate.hasNext()) {
                Object item = delegate.next();

                if (item instanceof ControllerOutputChunk chunk) {
                    if (DuplexControllerParallelSupport.shouldSuppressStreamChunk(chunk, true)) {
                        continue;
                    }
                    if (DuplexControllerParallelSupport.shouldEndControllerStream(chunk, streamTaskId, true)) {
                        Loggers.CONTROLLER.info(
                                "Controller stream completed for session {} task {}",
                                sessionId,
                                streamTaskId);
                        nextItem = item;
                        finishAfterNext = true;
                        return true;
                    }
                }

                nextItem = item;
                return true;
            }

            finishStream();
            return false;
        }

        @Override
        public Object next() {
            if (done || nextItem == null) {
                throw new java.util.NoSuchElementException();
            }
            Object result = nextItem;
            nextItem = null;
            if (finishAfterNext) {
                finishAfterNext = false;
                finishStream();
            }
            return result;
        }

        private void finishStream() {
            if (!done) {
                done = true;
                controller.releaseStreamRef(agentId, sessionId, session, streamTaskId);
            }
        }

        @Override
        public void close() {
            finishStream();
        }
    }
}
