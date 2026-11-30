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
 *
 * <p>Apps should depend on this interface; construct the default HTTP/A2A client via
 * {@link #streaming(String, String, Object, boolean)} rather than {@code StreamingRemoteAgent}.</p>
 */
public interface A2aCapableRemoteAgent {

    // 默认远程 Agent 的 Rust facade 属于 L2；L1 保留接口供自定义实现，但不暴露该工厂。
    // ANDROID_PROFILE_BEGIN:a2a_remote
    /**
     * Default streaming A2A remote client ({@link StreamingRemoteAgent}) for resourceMgr registration.
     *
     * @param agentId            remote agent id / name
     * @param description        remote description shown to the host
     * @param agentCardResolver  card discovery (e.g. dynamic baseUrl resolver)
     * @param streaming          whether invokeStreaming is enabled
     */
    static A2aCapableRemoteAgent streaming(
            String agentId,
            String description,
            Object agentCardResolver,
            boolean streaming) {
        return new StreamingRemoteAgent(
                agentId,
                "",
                description,
                null,
                ProtocolEnum.A2A,
                Map.of("kwargs", Map.of(
                        "agentCardResolver", agentCardResolver,
                        "agentName", agentId,
                        "streaming", streaming)));
    }
    // ANDROID_PROFILE_END

    String getAgentId();

    boolean isStreamingEnabled();

    Object invoke(Map<String, Object> inputs, Double timeoutSeconds) throws Exception;

    Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws Exception;

    boolean cancelRemoteTask(String taskId);

    void stop();
}
