/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.CockpitController;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.ControllerAgent;
import com.openjiuwen.core.singleagent.ReActControllerAgent;

/**
 * Publishes a synthetic {@link com.openjiuwen.core.controller.schema.InputEvent} for ui-agent
 * async MCP progress delivered via A2A.
 */
public final class RemoteDelegationProgressEventPublisher {

    private RemoteDelegationProgressEventPublisher() {
    }

    public static void publish(
            Object agent,
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        if (session == null || payload == null) {
            return;
        }
        CockpitController controller = resolveCockpitController(agent);
        if (controller == null) {
            Loggers.AGENT.warning(
                    "Remote delegation progress not published: host agent has no CockpitController");
            return;
        }
        controller.publishRemoteDelegationProgress(session, payload);
        Loggers.AGENT.info(
                "[REMOTE-A2A-PROGRESS] routed synthetic progress speak sessionId={}, stage={}, mcpTaskId={}, toolName={}",
                payload.getSaSessionId(),
                payload.getStage(),
                payload.getMcpTaskId(),
                payload.getToolName());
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
