/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerAccess;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.duplexagent.matcher.MatcherRegistry;
import com.openjiuwen.core.duplexagent.matcher.TaskMatcher;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.duplexagent.ua.NoOpUaCommitListener;
import com.openjiuwen.core.duplexagent.ua.SessionUaGate;
import com.openjiuwen.core.duplexagent.ua.UaCommitListener;
import com.openjiuwen.core.session.AgentSessionApi;

/**
 * Hollow thin-shell {@link Controller}: MatcherRegistry + config holders only.
 * <p>
 * Java EQ / {@code DuplexTaskScheduler} / routing were removed; publish* and
 * stream must go through rust JNI ({@link DuplexControllerApiProxy}).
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
        // Hollow: TaskManager only — no ParallelEventQueue / DuplexTaskScheduler.
        TaskManager taskManager = new TaskManager(config);
        ControllerAccess.initParallelComponents(
                this, card, config, abilityManager, contextEngine, taskManager, null, null);
    }

    public SessionUaGate getSessionUaGate() {
        return sessionUaGate;
    }

    public UaCommitListener getUaCommitListener() {
        return uaCommitListener;
    }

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
        // RoutingEventHandler wiring removed with Java scheduler.
    }

    @Override
    public void setEventHandler(EventHandler eventHandler) {
        super.setEventHandler(eventHandler);
    }

    @Override
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        publishBackgroundDelegationComplete(session, payload, BackgroundCompletionQueryFormatter.DEFAULT);
    }

    @Override
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter queryFormatter) {
        refuseJavaPublish("publishBackgroundDelegationComplete");
    }

    @Override
    public void publishRemoteDelegationProgress(
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        refuseJavaPublish("publishRemoteDelegationProgress");
    }

    @Override
    public void publishMcpAsyncTaskProgress(
            AgentSessionApi session,
            McpAsyncTaskProgressPayload payload) {
        refuseJavaPublish("publishMcpAsyncTaskProgress");
    }

    private static void refuseJavaPublish(String op) {
        Loggers.CONTROLLER.warning(
                "[duplex-runtime] runtime=rust op={} refused on hollow DuplexController "
                        + "(use DuplexControllerApiProxy → JNI)",
                op);
    }

    /** @deprecated Java EQ removed; no-op. */
    public void releaseBackgroundCompletionPin(String sessionId) {
    }

    EventQueue eventQueueOrNull() {
        return ControllerAccess.eventQueue(this);
    }
}
