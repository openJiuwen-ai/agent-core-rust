/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.drunner.remoteclient;

import java.util.Map;
import java.util.function.Consumer;

/**
 * Enhanced remote-agent facade with A2A streaming, cancellation, and {@code input_required} support.
 *
 * <p>Distinct from the built-in {@link RemoteAgent} in this package (submodule baseline).</p>
 */
public interface A2aCapableRemoteAgent {

    String getAgentId();

    boolean isStreamingEnabled();

    Object invoke(Map<String, Object> inputs, Double timeoutSeconds) throws Exception;

    Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws Exception;

    boolean cancelRemoteTask(String taskId);

    void stop();
}
