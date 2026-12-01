package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import com.fasterxml.jackson.core.JsonProcessingException;
/**
 * Thin {@link AgentSessionApi} for duplex rail dispatch: advertises an OUTPUT
 * writer so demo emitters pass {@code hasOutputStream}, and forwards
 * {@link #writeStream(Object)} / env / state into the live Rust session via
 * {@link JniAgentSessionApi}.
 *
 * <p>Does not own a separate JVM stream channel — A2A polls the Rust
 * scheduler-registered session that this forwards into. Env/state forwarding
 * is required so Context Hub rails ({@code CmsFactScope}) see {@code deviceId}
 * seeded on the Rust session (pure-Java path keeps one in-process session).
 */
public final class ForwardingAgentSessionApi extends AgentSessionApi {
    private static final Logger LOG = LoggerFactory.getLogger(ForwardingAgentSessionApi.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    public ForwardingAgentSessionApi(String sessionId) {
        super(sessionId, null, null, List.of(StreamMode.OUTPUT));
    }

    @Override
    public Object getEnv(String key) {
        String sessionId = getSessionId();
        if (sessionId != null && !sessionId.isBlank() && key != null && !key.isBlank()) {
            Optional<String> nativeValue = ExceptionBoundary.call("session.getEnv", () -> {
                try {
                    return Optional.ofNullable(
                            JniAgentSessionApi.nativeGetEnvBySessionId(sessionId, key));
                } catch (IllegalStateException | UnsatisfiedLinkError e) {
                    LOG.error("ForwardingAgentSessionApi.getEnv: " + e.getMessage());
                    return Optional.<String>empty();
                }
            });
            if (nativeValue.isPresent()) {
                return nativeValue.get();
            }
        }
        return super.getEnv(key);
    }

    @Override
    public Object getEnv(String key, Object defaultValue) {
        Object val = getEnv(key);
        return val != null ? val : defaultValue;
    }

    @Override
    public Object getState(Object key) {
        String sessionId = getSessionId();
        String keyStr = key == null ? null : String.valueOf(key);
        if (sessionId != null && !sessionId.isBlank() && keyStr != null && !keyStr.isBlank()) {
            Optional<String> nativeValue = ExceptionBoundary.call("session.getState", () -> {
                try {
                    return Optional.ofNullable(
                            JniAgentSessionApi.nativeGetStateBySessionId(sessionId, keyStr));
                } catch (IllegalStateException | UnsatisfiedLinkError e) {
                    LOG.error("ForwardingAgentSessionApi.getState: " + e.getMessage());
                    return Optional.<String>empty();
                }
            });
            if (nativeValue.isPresent()) {
                return decodeNativeStateValue(nativeValue.get());
            }
        }
        return super.getState(key);
    }

    /**
     * Native state is JSON-encoded. In-process Java sessions return Map/List for
     * structured values; decode here so rails like
     * {@code InFlightLocalToolInterruptRail.resolveA2aTaskId} can use
     * {@code instanceof Map}.
     */
    @SuppressWarnings("unchecked")
    private static Object decodeNativeStateValue(String raw) {
        String trimmed = raw.trim();
        if (trimmed.startsWith("{")) {
            return readJsonOrRaw(raw, Map.class);
        }
        if (trimmed.startsWith("[")) {
            return readJsonOrRaw(raw, List.class);
        }
        return raw;
    }

    /**
     * 按目标类型解析 JSON 文本，解析失败时退回原始文本。
     *
     * @param raw        原始 JSON 文本
     * @param targetType 期望解析出的 Java 类型
     * @return 解析结果，或原始文本
     */
    private static Object readJsonOrRaw(String raw, Class<?> targetType) {
        try {
            return MAPPER.readValue(raw, targetType);
        } catch (JsonProcessingException ignored) {
            return raw;
        }
    }

    @Override
    public void updateState(Map<String, Object> data) {
        if (data != null && !data.isEmpty()) {
            super.updateState(data);
            String sessionId = getSessionId();
            if (sessionId != null && !sessionId.isBlank()) {
                try {
                    JniAgentSessionApi.nativeUpdateStateBySessionId(
                            sessionId, MAPPER.writeValueAsString(data));
                } catch (JsonProcessingException e) {
                    LOG.error("ForwardingAgentSessionApi.updateState: " + e.getMessage());
                }
            }
        }
    }

    @Override
    public void writeStream(Object data) {
        String sessionId = getSessionId();
        if (sessionId == null || sessionId.isBlank() || data == null) {
            return;
        }
        ExceptionBoundary.recoverRun("session.writeStream", t ->
                LOG.error("ForwardingAgentSessionApi.writeStream: " + t.getMessage()),
                () -> JniAgentSessionApi.nativeWriteStreamBySessionId(sessionId, toOutputSchemaJson(data)));
    }

    @SuppressWarnings("unchecked")
    private static String toOutputSchemaJson(Object data) throws Exception {
        if (data instanceof OutputSchema schema) {
            Map<String, Object> map = new LinkedHashMap<>();
            map.put("type", schema.getType());
            map.put("index", schema.getIndex());
            map.put("payload", schema.getPayload());
            return MAPPER.writeValueAsString(map);
        }
        if (data instanceof Map<?, ?> raw) {
            Map<String, Object> map = new LinkedHashMap<>();
            raw.forEach((k, v) -> map.put(String.valueOf(k), v));
            return MAPPER.writeValueAsString(map);
        }
        return MAPPER.writeValueAsString(data);
    }
}
