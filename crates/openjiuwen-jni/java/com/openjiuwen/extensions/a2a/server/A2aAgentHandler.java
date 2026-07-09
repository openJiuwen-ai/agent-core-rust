/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import java.util.Iterator;
import java.util.Map;

/**
 * Extension point for executing a local agent behind an A2A server.
 * <p>
 * Mirrors AgentScope's {@code AgentRunner}, but uses openJiuwen {@code Map} inputs/outputs
 * instead of {@code Msg}/{@code Event}.
 */
public interface A2aAgentHandler {

    /** Agent name used to build the published AgentCard. */
    String getAgentName();

    /** Agent description used to build the published AgentCard. */
    String getAgentDescription();

    /** Blocking invocation. */
    Map<String, Object> invoke(Map<String, Object> inputs, A2aRequestContext context) throws Exception;

    /** Streaming invocation. */
    Iterator<Map<String, Object>> stream(Map<String, Object> inputs, A2aRequestContext context) throws Exception;

    /** Cancel an in-flight task. */
    void cancel(String taskId);
}
