/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.progress;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;

/**
 * Publishes a synthetic {@link com.openjiuwen.core.controller.schema.InputEvent} for delegated
 * MCP async task progress on the DA delegate session.
 */
public final class McpAsyncTaskProgressEventPublisher {

    private McpAsyncTaskProgressEventPublisher() {
    }

    /**
     * Preferred thin-shell entry: publishes via {@link DuplexControllerApi}
     * (proxy or concrete controller).
     */
    public static void publish(
            DuplexControllerApi duplex,
            AgentSessionApi delegateSession,
            McpAsyncTaskProgressPayload payload) {
        if (duplex == null || delegateSession == null || payload == null) {
            return;
        }
        McpAsyncTaskProgressHolder.capture(payload);
        if (payload.isInputRequired()) {
            McpAsyncTaskProgressDeliveryLatch.register(payload.getMcpTaskId(), payload.getStage());
        }
        duplex.publishMcpAsyncTaskProgress(delegateSession, payload);
        Loggers.AGENT.info(
                "[MCP-TASK-PROGRESS-DA] published stage={}, mcpTaskId={}, delegateSessionId={}",
                payload.getStage(),
                payload.getMcpTaskId(),
                delegateSession.getSessionId());
    }

    /**
     * Legacy overload for callers that still hold a concrete {@link Controller}.
     */
    public static void publish(
            Controller controller,
            AgentSessionApi delegateSession,
            McpAsyncTaskProgressPayload payload) {
        if (controller == null || delegateSession == null || payload == null) {
            return;
        }
        if (!(controller instanceof DuplexControllerApi duplex)) {
            Loggers.AGENT.warning(
                    "MCP async task progress not published: controller is not DuplexControllerApi");
            return;
        }
        publish(duplex, delegateSession, payload);
    }
}
