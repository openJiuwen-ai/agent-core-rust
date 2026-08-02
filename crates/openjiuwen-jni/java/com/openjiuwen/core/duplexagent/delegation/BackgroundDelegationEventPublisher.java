/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatterSource;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationHandoff;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.ControllerAgent;

import java.util.Map;

/**
 * Publishes a synthetic {@link com.openjiuwen.core.controller.schema.InputEvent}
 * through the host agent's {@link DuplexControllerApi}.
 * <p>
 * Intentionally avoids a compile-time dependency on {@code react.*}: formatter resolution uses
 * {@link BackgroundCompletionQueryFormatterSource}; controller resolution uses
 * {@link DuplexHostAgent} / {@link ControllerAgent}.
 * <p>
 * Framework-internal publisher. Application / demo code must use
 * {@link com.openjiuwen.core.duplexagent.DuplexDelegationSession#publishBackgroundCompletion}.
 */
public final class BackgroundDelegationEventPublisher {

    private BackgroundDelegationEventPublisher() {
    }

    public static void publish(
            Object agent,
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        if (session == null || payload == null) {
            return;
        }
        DuplexControllerApi controller = resolveDuplexController(agent);
        if (controller == null) {
            Loggers.AGENT.warning(
                    "Background delegation completion not published: host agent has no DuplexControllerApi");
            return;
        }
        if (!isEnabled(controller.getConfig())) {
            return;
        }
        controller.publishBackgroundDelegationComplete(
                session, payload, resolveQueryFormatter(agent));
    }

    private static BackgroundCompletionQueryFormatter resolveQueryFormatter(Object agent) {
        BackgroundCompletionQueryFormatterSource source = resolveFormatterSource(agent);
        if (source != null && source.getBackgroundCompletionQueryFormatter() != null) {
            return source.getBackgroundCompletionQueryFormatter();
        }
        return BackgroundCompletionQueryFormatter.DEFAULT;
    }

    private static BackgroundCompletionQueryFormatterSource resolveFormatterSource(Object agent) {
        if (agent instanceof BackgroundCompletionQueryFormatterSource source) {
            return source;
        }
        if (agent == null) {
            return null;
        }
        try {
            Object runtimeConfig = agent.getClass().getMethod("getRuntimeConfig").invoke(agent);
            if (runtimeConfig instanceof BackgroundCompletionQueryFormatterSource source) {
                return source;
            }
        } catch (ReflectiveOperationException ignored) {
            // Host agent has no runtime-config accessor.
        }
        return null;
    }

    public static boolean isEnabled(ControllerConfig config) {
        return DuplexControllerConfigSupport.isBackgroundCompletionEventEnabled(config);
    }

    /** @deprecated use {@link BackgroundDelegationHandoff#forceFinishResult()} */
    @Deprecated
    public static Map<String, Object> handoffForceFinishResult() {
        return BackgroundDelegationHandoff.forceFinishResult();
    }

    private static DuplexControllerApi resolveDuplexController(Object agent) {
        if (agent instanceof DuplexHostAgent host) {
            return host.getDuplexController();
        }
        if (agent instanceof ControllerAgent controllerAgent) {
            Controller controller = controllerAgent.getController();
            return controller instanceof DuplexControllerApi duplex ? duplex : null;
        }
        return null;
    }
}
