/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.CockpitController;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.session.AgentSessionApi;

/**
 * Publishes a synthetic {@link com.openjiuwen.core.controller.schema.InputEvent} for delegated
 * MCP async task progress on the DA delegate session.
 */
public final class McpAsyncTaskProgressEventPublisher {

    private McpAsyncTaskProgressEventPublisher() {
    }

    public static void publish(
            Controller controller,
            AgentSessionApi delegateSession,
            McpAsyncTaskProgressPayload payload) {
        if (controller == null || delegateSession == null || payload == null) {
            return;
        }
        if (!(controller instanceof CockpitController cockpit)) {
            Loggers.AGENT.warning(
                    "MCP async task progress not published: controller is not CockpitController");
            return;
        }
        McpAsyncTaskProgressHolder.capture(payload);
        if (payload.isInputRequired()) {
            McpAsyncTaskProgressDeliveryLatch.register(payload.getMcpTaskId(), payload.getStage());
        }
        cockpit.publishMcpAsyncTaskProgress(delegateSession, payload);
        Loggers.AGENT.info(
                "[MCP-TASK-PROGRESS-DA] published stage={}, mcpTaskId={}, delegateSessionId={}",
                payload.getStage(),
                payload.getMcpTaskId(),
                delegateSession.getSessionId());
    }
}
