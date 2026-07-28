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

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;

/**
 * SDK-backed A2A remote agent with streaming and task cancellation.
 *
 * <p>This is a thin native-delegation shell. The constructor still builds a
 * Java {@link A2ARemoteClient} (which owns the {@code agentCardResolver}-based
 * dynamic url discovery + the {@code JniA2aClient} native streaming poll loop -
 * runtime Java state Rust cannot reach), then hands it to Rust via
 * {@link #nativeCreate}. All orchestration (start -> invoke/stream -> error
 * translation) lives in the Rust
 * {@code openjiuwen_core::runner::remoteclient::StreamingRemoteAgent}, which
 * holds the {@code A2ARemoteClient} wrapped as a Rust {@code RemoteClient}
 * ({@code JniA2aRemoteClient}). {@code invoke}/{@code invokeStreaming}/
 * {@code cancelRemoteTask}/{@code stop} delegate here.</p>
 *
 * <p>Use this instead of {@link RemoteAgent} when A2A streaming or
 * {@code input_required} resume is required.</p>
 */
public final class StreamingRemoteAgent implements A2aCapableRemoteAgent {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final String agentId;
    private final boolean streamingEnabled;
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
        // The Java A2ARemoteClient owns url discovery + the native streaming
        // poll loop; Rust wraps it (GlobalRef) as a RemoteClient. createA2a
        // returns RemoteClient (the object is an A2ARemoteClient instance at
        // runtime); we hand it to nativeCreate as Object.
        RemoteClient client = JiuwenA2aRemoteClientFactory.createA2a(
                clientConfig,
                card instanceof AgentCard agentCard
                        ? agentCard
                        : AgentCard.builder().id(agentId).name(agentId).description(description).build());
        Object streaming = kwargs.get("streaming");
        this.streamingEnabled = streaming == null || Boolean.parseBoolean(String.valueOf(streaming));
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
        String inputsJson = MAPPER.writeValueAsString(inputs != null ? inputs : Map.of());
        double timeout = timeoutSeconds != null ? timeoutSeconds : 0.0;
        String resultJson = nativeInvoke(handle, inputsJson, timeout);
        return unwrapResult(resultJson);
    }

    @Override
    public Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws Exception {
        String inputsJson = MAPPER.writeValueAsString(inputs != null ? inputs : Map.of());
        String resultJson = nativeInvokeStreaming(handle, inputsJson, onEvent);
        Object obj = unwrapResult(resultJson);
        return obj instanceof Map<?, ?> map ? stringifyKeys(map) : Map.of("output", String.valueOf(obj));
    }

    @Override
    public boolean cancelRemoteTask(String taskId) {
        return nativeCancel(handle, taskId != null ? taskId : "");
    }

    @Override
    public void stop() {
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

    /**
     * Parse the Rust envelope
     * {@code {"result_type":"ok|error","data":{...},"code":N,"message":"..."}}
     * and either return the {@code data} payload (as a {@code Map}/{@code List}
     * /scalar) or throw a {@link BaseError} carrying the Rust error code +
     * message.
     */
    private Object unwrapResult(String resultJson) throws Exception {
        JsonNode node = MAPPER.readTree(resultJson);
        String type = node.has("result_type") ? node.get("result_type").asText() : "ok";
        if ("error".equals(type)) {
            int code = node.has("code") ? node.get("code").asInt() : StatusCode.REMOTE_AGENT_EXECUTION_ERROR.getCode();
            String message = node.has("message") ? node.get("message").asText() : "remote agent error";
            throw ErrorHelper.buildError(
                    StatusCode.REMOTE_AGENT_EXECUTION_ERROR,
                    message,
                    null,
                    null,
                    Map.of("agent_id", agentId, "rust_code", String.valueOf(code)));
        }
        JsonNode data = node.get("data");
        if (data == null || data.isNull()) {
            return Map.of();
        }
        return MAPPER.treeToValue(data, Object.class);
    }

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new LinkedHashMap<>();
        map.forEach((key, value) -> result.put(String.valueOf(key), value));
        return result;
    }

    // --- native methods (implemented in openjiuwen-jni) ---

    private native long nativeCreate(Object client, String agentId, boolean streamingEnabled);

    private native String nativeInvoke(long handle, String inputsJson, double timeout);

    private native String nativeInvokeStreaming(long handle, String inputsJson, Consumer<Map<String, Object>> onEvent);

    private native boolean nativeCancel(long handle, String taskId);

    private native void nativeStop(long handle);

    private native void nativeDestroy(long handle);
}
