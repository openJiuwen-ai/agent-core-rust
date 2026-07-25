/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.CockpitController;
import com.openjiuwen.core.controller.CockpitControllerConfigSupport;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.react.ReactRuntimeConfig;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.ControllerAgent;
import com.openjiuwen.core.singleagent.ReActControllerAgent;

import java.util.Map;

/**
 * Publishes a synthetic {@link com.openjiuwen.core.controller.schema.InputEvent}
 * through the host agent's {@link CockpitController}.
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
        CockpitController controller = resolveCockpitController(agent);
        if (controller == null) {
            Loggers.AGENT.warning(
                    "Background delegation completion not published: host agent has no CockpitController");
            return;
        }
        if (!isEnabled(controller.getConfig())) {
            return;
        }
        controller.publishBackgroundDelegationComplete(
                session, payload, resolveQueryFormatter(agent));
    }

    private static BackgroundCompletionQueryFormatter resolveQueryFormatter(Object agent) {
        if (agent instanceof ReActControllerAgent reactAgent) {
            ReactRuntimeConfig runtimeConfig = reactAgent.getRuntimeConfig();
            if (runtimeConfig != null && runtimeConfig.getBackgroundCompletionQueryFormatter() != null) {
                return runtimeConfig.getBackgroundCompletionQueryFormatter();
            }
        }
        return BackgroundCompletionQueryFormatter.DEFAULT;
    }

    public static boolean isEnabled(ControllerConfig config) {
        return CockpitControllerConfigSupport.isBackgroundCompletionEventEnabled(config);
    }

    public static Map<String, Object> handoffForceFinishResult() {
        return Map.of("result_type", "background_delegation_handoff");
    }

    private static CockpitController resolveCockpitController(Object agent) {
        if (agent instanceof ReActControllerAgent reactAgent) {
            return reactAgent.getController();
        }
        if (agent instanceof ControllerAgent controllerAgent) {
            Controller controller = controllerAgent.getController();
            return controller instanceof CockpitController cockpit ? cockpit : null;
        }
        return null;
    }
}
