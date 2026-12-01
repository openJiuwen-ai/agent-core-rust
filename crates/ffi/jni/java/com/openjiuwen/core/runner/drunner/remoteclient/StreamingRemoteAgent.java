/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.drunner.remoteclient;

import com.openjiuwen.extensions.a2a.client.A2ARemoteClient;
import com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientFactory;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.runner.drunner.DistributedRunner;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * SDK-backed A2A remote agent with streaming and task cancellation.
 *
 * <p>Layering: orchestration AND transport live in Rust — {@code invoke}/
 * {@code invokeStreaming} serialize inputs and call {@code nativeInvoke}/
 * {@code nativeInvokeStreaming}, which resolve the per-invoke endpoint via
 * {@link A2ARemoteClient#resolveEndpointPair()} (one data round-trip per
 * invoke, on the session thread — the {@code agentCardResolver} reads
 * thread-local session state) and drive the pure-Rust
 * {@code A2aRemoteClient}/{@code LfA2aClient}. Construction still builds a
 * Java {@link A2ARemoteClient}, but {@code nativeCreate} keeps it only as a
 * thin data source: endpoint resolution + the card/config template. No Java
 * poll/merge/on-event orchestration remains on the hot path.
 * {@code cancelRemoteTask} prefers the Java client (native {@code JniA2aClient}
 * tasks/cancel) and falls back to {@code nativeCancel} on failure;
 * {@code nativeStop}/{@code nativeDestroy} complete the lifecycle.</p>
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
        String effectiveVersion = version != null ? version : "";
        String effectiveTopic = topic != null ? topic : DistributedRunner.agentTopic(agentId, effectiveVersion);
        RemoteClientConfig clientConfig = RemoteClientConfig.builder()
                .id(agentId)
                .version(effectiveVersion)
                .description(description)
                .topic(effectiveTopic)
                .protocol(protocol != null ? protocol : ProtocolEnum.A2A)
                .url(url)
                .kwargs(kwargs)
                .build();
        Object card = kwargs.get("card");
        AgentCard openjiuwenCard = card instanceof AgentCard agentCard
                ? agentCard
                : AgentCard.builder().id(agentId).name(agentId).description(description).build();
        RemoteClient client = JiuwenA2aRemoteClientFactory.createA2a(
                clientConfig,
                openjiuwenCard);
        if (!(client instanceof A2ARemoteClient a2a)) {
            throw new IllegalStateException(
                    "JiuwenA2aRemoteClientFactory.createA2a must return A2ARemoteClient, got "
                            + (client != null ? client.getClass().getName() : "null"));
        }
        this.a2aClient = a2a;
        Object streaming = kwargs.get("streaming");
        this.streamingEnabled = streaming == null || Boolean.parseBoolean(String.valueOf(streaming));
        String transportConfigJson = buildTransportConfig(kwargs, openjiuwenCard);

        this.handle = nativeCreate(client, agentId, this.streamingEnabled, transportConfigJson);
    }

    /** 组装 A2A transport config 并序列化成 JSON（含 AgentCard/auth/ssl 开关）。 */
    private static String buildTransportConfig(Map<String, Object> kwargs, Object openjiuwenCard) {
        // Keep the native facade: it resolves the per-invoke endpoint through
        // this a2aClient (thin data) and drives the pure-Rust transport;
        // cancel falls back to it, and stop/destroy complete the lifecycle.
        Map<String, Object> transportConfig = new LinkedHashMap<>();
        // Ship the native openjiuwen AgentCard (camelCase inputParams/outputParams)
        // as data; rust openjiuwen_agent_card_to_a2a is the single A2A converter.
        try {
            @SuppressWarnings("unchecked")
            Map<String, Object> cardMap = MAPPER.convertValue(openjiuwenCard, Map.class);
            transportConfig.put("card", cardMap);
        } catch (IllegalArgumentException e) {
            transportConfig.put("card", Map.of());
        }
        if (kwargs.get("auth_headers") instanceof Map<?, ?> authHeaders) {
            transportConfig.put("auth_headers", authHeaders);
        }
        if (kwargs.get("verify_ssl") != null) {
            transportConfig.put("verify_ssl", Boolean.parseBoolean(String.valueOf(kwargs.get("verify_ssl"))));
        }
        if (kwargs.get("ssl_cert") != null) {
            transportConfig.put("ssl_cert", String.valueOf(kwargs.get("ssl_cert")));
        }
        String transportConfigJson;
        try {
            transportConfigJson = MAPPER.writeValueAsString(transportConfig);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to serialize A2A transport config", e);
        }
        return transportConfigJson;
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
    public Object invoke(Map<String, Object> inputs, Double timeoutSeconds) throws java.io.IOException {
        // Delegate to the Rust `StreamingRemoteAgent` facade (native): it
        // resolves the per-invoke endpoint via this agent's
        // `A2ARemoteClient.resolveEndpointPair()` (thin data) and drives
        // the pure-Rust transport — the Java A2A poll/merge/on-event
        // orchestration is retired.
        String json = nativeInvoke(handle, serializeInputs(inputs), timeoutSeconds != null ? timeoutSeconds : 0.0);
        return parseResultEnvelope(json);
    }

    @Override
    public Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws java.io.IOException {
        // Rust `StreamingRemoteAgent::invoke_streaming` drives the
        // pure-Rust transport (tool-column forwarding happens inside
        // `client_stream::send_streaming`) and pushes each host-transformed
        // `RemoteStreamFrame` back through this Java `Consumer` via the JNI
        // forwarder (`nativeInvokeStreaming`), so the caller's mid-flight
        // onEvent handling is preserved.
        // Typed local (not an inline ternary): the native param is Object,
        // so an inline `cond ? onEvent : o -> {}` has no lambda target type.
        Consumer<Map<String, Object>> effectiveOnEvent = onEvent != null ? onEvent : event -> { };
        String json = nativeInvokeStreaming(handle, serializeInputs(inputs), effectiveOnEvent);
        return parseResultEnvelopeAsMap(json);
    }

    @Override
    public boolean cancelRemoteTask(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return false;
        }
         {
            a2aClient.start();
            return a2aClient.cancelTask(taskId);
        } 
    }

    @Override
    public void stop() {
        a2aClient.stop();
        nativeStop(handle);
    }

    /**
     * Release the Rust handle. Best-effort; the JVM may never finalize an
     * object that is still referenced, so long-lived agents should also be
     * explicitly stopped.
     */
    /** 显式释放 native 资源；finalize 机制已废弃（JEP 421），不再实现。 */
    public void destroy() {
        if (handle != 0) {
            nativeDestroy(handle);
        }
    }

    private RuntimeException translateRuntime(Throwable e) {
        if (e instanceof BaseError) {
            return (BaseError) e;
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

    // --- JSON marshalling for native invoke/invokeStreaming envelopes ---

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static String serializeInputs(Map<String, Object> inputs) {
        try {
            return MAPPER.writeValueAsString(inputs != null ? inputs : Map.of());
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "Failed to serialize A2A inputs", null, e, java.util.Map.of());
        }
    }

    /**
     * Parse the Rust result envelope:
     *   - ok:    `{"result_type":"ok","data":{...map...}}`
     *   - error: `{"result_type":"error","code":N,"message":"..."}`
     * Returns the `data` map on ok; throws a translated error on error.
     */
    @SuppressWarnings("unchecked")
    private Object parseResultEnvelope(String json) {
        if (json == null || json.isBlank()) {
            return Map.of();
        }
        return ExceptionBoundary.recover("parseResultEnvelope", t -> {
            if (t instanceof BaseError be) {
                throw be;
            }
            throw translateRuntime(t);
        }, () -> {
            Object parsed = MAPPER.readValue(json, Object.class);
            if (!(parsed instanceof Map<?, ?> envelope)) {
                return Map.of();
            }
            String resultType = String.valueOf(envelope.get("result_type"));
            if ("ok".equalsIgnoreCase(resultType)) {
                return extractOkData(envelope);
            }
            throw buildEnvelopeError(envelope);
        });
    }

    /**
     * ok 信封：Map 数据统一键类型，非 Map 原样返回，null 用空 Map 兜底。
     *
     * @param envelope 已解析的信封 Map
     * @return 信封里的 data
     */
    private static Object extractOkData(Map<?, ?> envelope) {
        Object data = envelope.get("data");
        if (data instanceof Map<?, ?> map) {
            return stringifyKeys(map);
        }
        return data != null ? data : Map.of();
    }

    /**
     * error 信封：按原有错误类型与消息文本组装异常（调用方直接抛出）。
     *
     * @param envelope 已解析的信封 Map
     * @return 待抛出的错误
     */
    private BaseError buildEnvelopeError(Map<?, ?> envelope) {
        // error envelope
        String message = String.valueOf(envelope.get("message"));
        Object code = envelope.get("code");
        return ErrorHelper.buildError(
                StatusCode.REMOTE_AGENT_EXECUTION_ERROR,
                null,
                message != null && !"null".equals(message) ? message : "A2A remote agent execution failed",
                null,
                Map.of("agent_id", agentId, "code", String.valueOf(code)));
    }

    /**
     * Parse the envelope like {@link #parseResultEnvelope} but coerce to the
     * interface's {@code Map<String,Object>} return type: the ok-envelope data
     * is the merged result map; a non-map data degrades to an empty map.
     */
    private Map<String, Object> parseResultEnvelopeAsMap(String json) {
        Object result = parseResultEnvelope(json);
        if (result instanceof Map<?, ?> map) {
            return (Map<String, Object>) map;
        }
        return Map.of();
    }

    // --- native methods (the rust `StreamingRemoteAgent` facade) ---

    private native long nativeCreate(Object client, String agentId, boolean streamingEnabled, String transportConfigJson);

    private native String nativeInvoke(long handle, String inputsJson, double timeout);

    private native String nativeInvokeStreaming(long handle, String inputsJson, Object onEvent);

    private native boolean nativeCancel(long handle, String taskId);

    private native void nativeStop(long handle);

    private native void nativeDestroy(long handle);
}
