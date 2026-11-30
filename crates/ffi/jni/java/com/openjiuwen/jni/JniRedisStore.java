package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.List;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge for the Rust in-process KV store ({@code InProcessRedisClient}).
 *
 * <p>Backs Java {@link com.openjiuwen.extensions.store.kv.RedisStore} with a
 * Rust map-backed store. The behavioral core (TTL/expiry, prefix scan, batch
 * chunking, exclusive set) lives in Rust; Java is a thin delegation shell (core
 * rule: Rust implements behavior, Java is a thin delegation glue layer).
 *
 * <p>Registry-id model: {@link #nativeCreate()} returns a process-unique id; Rust
 * keeps an {@code Arc<InProcessRedisClient>} in a global registry. Each KV op
 * takes that id. Values cross as JSON (Java {@code Object} <-> Rust
 * {@code RedisValue}).
 *
 * <p>Real-Redis client wiring (Jedis/Lettuce) is a deferred gap (3e) - not on the
 * 3d-5 smoke or 3d-6 SystemAgent path (RedisStore backs A2A task stores only).
 */
public final class JniRedisStore {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    static {
        NativeLibLoader.load();
    }

    private JniRedisStore() {
    }

    public static native String nativeCreate();

    public static native void nativeDispose(String handle);

    public static native void nativeSet(String handle, String key, String valueJson);

    public static native String nativeGet(String handle, String key);

    public static native boolean nativeExists(String handle, String key);

    public static native void nativeDelete(String handle, String key);

    public static native boolean nativeExclusiveSet(String handle, String key, String valueJson, String expiryJson);

    public static native String nativeGetByPrefix(String handle, String prefix);

    public static native void nativeDeleteByPrefix(String handle, String prefix, String batchSizeJson);

    public static native String nativeMget(String handle, String keysJson);

    public static native int nativeBatchDelete(String handle, String keysJson, String batchSizeJson);

    // --- Java-friendly wrappers ---

    public static String create() {
        return nativeCreate();
    }

    public static void dispose(String handle) {
        nativeDispose(handle);
    }

    public static void set(String handle, String key, Object value) {
        try {
            nativeSet(handle, key, value != null ? MAPPER.writeValueAsString(value) : "null");
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniRedisStore.set serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static Object get(String handle, String key) {
        String json = nativeGet(handle, key);
        if (json == null || json.isEmpty() || "null".equals(json)) {
            throw new IllegalStateException("get() returned no value");
        }
        try {
            return MAPPER.readValue(json, Object.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniRedisStore.get deserialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static boolean exists(String handle, String key) {
        return nativeExists(handle, key);
    }

    public static void delete(String handle, String key) {
        nativeDelete(handle, key);
    }

    public static boolean exclusiveSet(String handle, String key, Object value, Integer expiry) {
        try {
            return nativeExclusiveSet(
                    handle,
                    key,
                    value != null ? MAPPER.writeValueAsString(value) : "null",
                    expiry != null ? MAPPER.writeValueAsString(expiry) : "null");
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniRedisStore.exclusiveSet serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    @SuppressWarnings("unchecked")
    public static Map<String, Object> getByPrefix(String handle, String prefix) {
        String json = nativeGetByPrefix(handle, prefix);
        try {
            return MAPPER.readValue(json, Map.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniRedisStore.getByPrefix deserialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void deleteByPrefix(String handle, String prefix, Integer batchSize) {
        try {
            nativeDeleteByPrefix(
                    handle,
                    prefix,
                    batchSize != null ? MAPPER.writeValueAsString(batchSize) : "null");
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniRedisStore.deleteByPrefix serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    @SuppressWarnings("unchecked")
    public static List<Object> mget(String handle, List<String> keys) {
        try {
            String keysJson = keys != null ? MAPPER.writeValueAsString(keys) : "null";
            String json = nativeMget(handle, keysJson);
            return MAPPER.readValue(json, List.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "JniRedisStore.mget failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static int batchDelete(String handle, List<String> keys, Integer batchSize) {
        try {
            String keysJson = keys != null ? MAPPER.writeValueAsString(keys) : "null";
            return nativeBatchDelete(
                    handle,
                    keysJson,
                    batchSize != null ? MAPPER.writeValueAsString(batchSize) : "null");
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniRedisStore.batchDelete serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }
}
