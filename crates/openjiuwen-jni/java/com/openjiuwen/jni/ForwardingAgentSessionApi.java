package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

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

    private static final ObjectMapper MAPPER = new ObjectMapper();

    public ForwardingAgentSessionApi(String sessionId) {
        super(sessionId, null, null, List.of(StreamMode.OUTPUT));
    }

    @Override
    public Object getEnv(String key) {
        String sessionId = getSessionId();
        if (sessionId != null && !sessionId.isBlank() && key != null && !key.isBlank()) {
            try {
                String raw = JniAgentSessionApi.nativeGetEnvBySessionId(sessionId, key);
                if (raw != null) {
                    return raw;
                }
            } catch (Exception e) {
                System.err.println("ForwardingAgentSessionApi.getEnv: " + e.getMessage());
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
            try {
                String raw = JniAgentSessionApi.nativeGetStateBySessionId(sessionId, keyStr);
                if (raw != null) {
                    return decodeNativeStateValue(raw);
                }
            } catch (Exception e) {
                System.err.println("ForwardingAgentSessionApi.getState: " + e.getMessage());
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
            try {
                return MAPPER.readValue(raw, Map.class);
            } catch (Exception ignored) {
                return raw;
            }
        }
        if (trimmed.startsWith("[")) {
            try {
                return MAPPER.readValue(raw, List.class);
            } catch (Exception ignored) {
                return raw;
            }
        }
        return raw;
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
                } catch (Exception e) {
                    System.err.println("ForwardingAgentSessionApi.updateState: " + e.getMessage());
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
        try {
            JniAgentSessionApi.nativeWriteStreamBySessionId(sessionId, toOutputSchemaJson(data));
        } catch (Exception e) {
            System.err.println("ForwardingAgentSessionApi.writeStream: " + e.getMessage());
        }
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
            if (!map.containsKey("type") && map.containsKey("type_")) {
                map.put("type", map.get("type_"));
            }
            return MAPPER.writeValueAsString(map);
        }
        return MAPPER.writeValueAsString(data);
    }
}
