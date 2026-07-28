/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.ControllerAgent;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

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
        DuplexControllerApi controller = resolveDuplexController(agent);
        if (controller == null) {
            Loggers.AGENT.warning(
                    "Remote delegation progress not published: host agent has no DuplexControllerApi");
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
