/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.drunner.remoteclient;

import com.openjiuwen.extensions.a2a.client.A2ARemoteClient;
import com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientFactory;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.runner.drunner.DistributedRunner;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;

/**
 * SDK-backed A2A remote agent with streaming and task cancellation.
 *
 * <p>Holds a Java {@link A2ARemoteClient} (agentCardResolver discovery +
 * {@code JniA2aClient} native poll loop). Hot-path {@code invoke}/
 * {@code invokeStreaming} call that client <b>directly</b> so mid-flight
 * {@code onEvent} / {@code JniRemoteToolColumn} forwarding is not deferred
 * behind a collect-all native {@code stream()} + nested {@code block_on}.
 * Native handle remains for cancel/stop/destroy parity with the sunk Rust
 * facade.</p>
 *
 * <p>Use this instead of {@link RemoteAgent} when A2A streaming or
 * {@code input_required} resume is required.</p>
 */
public final class StreamingRemoteAgent implements A2aCapableRemoteAgent {

    private final String agentId;
    private final boolean streamingEnabled;
    private final A2ARemoteClient a2aClient;
    private final long handle;

    public StreamingRemoteAgent(String agentId, String version, String description, String topic,
                                ProtocolEnum protocol, Map<String, Object> config) {
        this.agentId = agentId;
        Map<String, Object> rawConfig = config != null ? new LinkedHashMap<>(config) : new LinkedHashMap<>();
        Map<String, Object> kwargs = rawConfig.get("kwargs") instanceof Map<?, ?> nestedKwargs
                ? stringifyKeys(nestedKwargs)
                : rawConfig;
        String url = rawConfig.get("url") != null ? String.valueOf(rawConfig.get("url")) : null;
        RemoteClientConfig clientConfig = RemoteClientConfig.builder()
                .id(agentId)
                .version(version != null ? version : "")
                .description(description)
                .topic(topic != null ? topic : DistributedRunner.agentTopic(agentId, version != null ? version : ""))
                .protocol(protocol != null ? protocol : ProtocolEnum.A2A)
                .url(url)
                .kwargs(kwargs)
                .build();
        Object card = kwargs.get("card");
        RemoteClient client = JiuwenA2aRemoteClientFactory.createA2a(
                clientConfig,
                card instanceof AgentCard agentCard
                        ? agentCard
                        : AgentCard.builder().id(agentId).name(agentId).description(description).build());
        if (!(client instanceof A2ARemoteClient a2a)) {
            throw new IllegalStateException(
                    "JiuwenA2aRemoteClientFactory.createA2a must return A2ARemoteClient, got "
                            + (client != null ? client.getClass().getName() : "null"));
        }
        this.a2aClient = a2a;
        Object streaming = kwargs.get("streaming");
        this.streamingEnabled = streaming == null || Boolean.parseBoolean(String.valueOf(streaming));
        // Keep native facade for cancel/stop/destroy; invoke hot-path uses a2aClient.
        this.handle = nativeCreate(client, agentId, this.streamingEnabled);
    }

    @Override
    public String getAgentId() {
        return agentId;
    }

    @Override
    public boolean isStreamingEnabled() {
        return streamingEnabled;
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Double timeoutSeconds) throws Exception {
        try {
            a2aClient.start();
            // Always use the Java streaming poll loop (even for invoke): the
            // rust client_stream forwards mid-flight frames to the tool column.
            // Avoids StreamingRemoteAgent.nativeInvoke → nested TOKIO_RUNTIME.block_on.
            return a2aClient.invoke(inputs, timeoutSeconds);
        } catch (Exception e) {
            throw translateRuntime(e);
        }
    }

    @Override
    public Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws Exception {
        try {
            a2aClient.start();
            return a2aClient.invokeStreaming(inputs, onEvent);
        } catch (Exception e) {
            throw translateRuntime(e);
        }
    }

    @Override
    public boolean cancelRemoteTask(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return false;
        }
        try {
            a2aClient.start();
            return a2aClient.cancelTask(taskId);
        } catch (Exception e) {
            // Fall back to native cancel if Java path fails.
            return nativeCancel(handle, taskId);
        }
    }

    @Override
    public void stop() {
        try {
            a2aClient.stop();
        } catch (Throwable ignored) {
            // best-effort
        }
        nativeStop(handle);
    }

    /**
     * Release the Rust handle. Best-effort; the JVM may never finalize an
     * object that is still referenced, so long-lived agents should also be
     * explicitly stopped.
     */
    @Override
    protected void finalize() throws Throwable {
        try {
            if (handle != 0) {
                nativeDestroy(handle);
            }
        } finally {
            super.finalize();
        }
    }

    private Exception translateRuntime(Exception e) {
        if (e instanceof BaseError) {
            return e;
        }
        String detail = e.getMessage();
        if (detail == null || detail.isBlank() || "null".equals(detail)) {
            Throwable c = e.getCause();
            while (c != null && (detail == null || detail.isBlank() || "null".equals(detail))) {
                detail = c.getMessage();
                if (detail == null || detail.isBlank()) {
                    detail = c.toString();
                }
                c = c.getCause();
            }
        }
        if (detail == null || detail.isBlank()) {
            detail = e.toString();
        }
        return ErrorHelper.buildError(
                StatusCode.REMOTE_AGENT_EXECUTION_ERROR,
                null,
                null,
                e,
                Map.of("agent_id", agentId, "reason", detail));
    }

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new LinkedHashMap<>();
        map.forEach((key, value) -> result.put(String.valueOf(key), value));
        return result;
    }

    // --- native methods (cancel/stop/destroy + create for handle lifecycle) ---

    private native long nativeCreate(Object client, String agentId, boolean streamingEnabled);

    private native boolean nativeCancel(long handle, String taskId);

    private native void nativeStop(long handle);

    private native void nativeDestroy(long handle);
}
