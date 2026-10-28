package com.openjiuwen.core.memory;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.jni.JniLongTermMemory;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Independently owned Rust long-term memory backed by SQLite.
 *
 * <p>Build and use on a worker thread on Android. A memory may be shared by
 * multiple agents. Closing it releases the Java owner's native handle; agents
 * already attached retain their own reference and continue working.</p>
 */
public final class LongTermMemory implements AutoCloseable {
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();
    private final String memoryId;
    private boolean closed;

    private LongTermMemory(String memoryId) {
        this.memoryId = memoryId;
    }

    public static Builder builder() {
        return new Builder();
    }

    /** JSON adapter for applications that already keep their model configuration as JSON. */
    public static LongTermMemory fromJson(String modelClientJson, String modelRequestJson, String memoryJson) {
        requireObject(modelClientJson, "model client");
        requireObject(modelRequestJson, "model request");
        JsonObject memory = requireObject(memoryJson, "memory");
        JsonElement path = memory.get("sqlite_path");
        if (path == null || !path.isJsonPrimitive() || !path.getAsJsonPrimitive().isString()
                || path.getAsString().isBlank()) {
            throw new IllegalArgumentException("Memory requires sqlite_path");
        }
        Map<String, Object> result = checked(JniLongTermMemory.create(
                modelClientJson, modelRequestJson, memoryJson));
        Object id = result.get("memory_id");
        if (!(id instanceof String) || ((String) id).isBlank()) {
            throw new IllegalStateException("Native memory creation did not return a handle");
        }
        return new LongTermMemory((String) id);
    }

    public synchronized Map<String, Object> searchMemory(String query, String userId, String scopeId, int limit) {
        requireOpen();
        if (userId == null || userId.isBlank() || scopeId == null || scopeId.isBlank()
                || limit < 1 || limit > 1000) {
            throw new IllegalArgumentException("Memory search requires userId, scopeId and limit in 1..1000");
        }
        return checked(JniLongTermMemory.search(memoryId, query == null ? "" : query, userId, scopeId, limit));
    }

    /** Opaque native handle for extension rails that assemble this resource. */
    public synchronized String nativeHandle() {
        requireOpen();
        return memoryId;
    }

    public synchronized boolean isClosed() {
        return closed;
    }

    /** 不删除数据库；只释放开发者持有的句柄，已装配的 Agent 仍持有原生引用。 */
    @Override
    public synchronized void close() {
        if (closed) return;
        checked(JniLongTermMemory.destroy(memoryId));
        closed = true;
    }

    private void requireOpen() {
        if (closed) throw new IllegalStateException("LongTermMemory is closed");
    }

    private static JsonObject requireObject(String json, String name) {
        JsonElement value;
        try {
            value = GSON.fromJson(json, JsonElement.class);
        } catch (RuntimeException failure) {
            // 不拼接原始配置或底层解析异常，避免异常消息包含凭证。
            throw new IllegalArgumentException("Invalid " + name + " configuration JSON");
        }
        if (value == null || !value.isJsonObject()) {
            throw new IllegalArgumentException("The " + name + " configuration must be a JSON object");
        }
        return value.getAsJsonObject();
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checked(String json) {
        Map<String, Object> result;
        try {
            result = GSON.fromJson(json, Map.class);
        } catch (RuntimeException failure) {
            throw new IllegalStateException("Invalid native memory response");
        }
        if (result == null) throw new IllegalStateException("Missing native memory response");
        if ("error".equals(result.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(result.get("message")));
        }
        return result;
    }

    public static final class Builder {
        private String sqlitePath;
        private ModelClientConfig modelClientConfig;
        private ModelRequestConfig modelRequestConfig;
        private Map<String, Object> embedding;

        private Builder() {}

        public Builder sqlitePath(String sqlitePath) {
            this.sqlitePath = sqlitePath;
            return this;
        }

        /** 配置记忆抽取模型；可以与 Agent 的对话模型分别配置。 */
        public Builder model(ModelClientConfig client, ModelRequestConfig request) {
            if (client == null || request == null) {
                throw new IllegalArgumentException("Memory model client and request configurations are required");
            }
            modelClientConfig = client;
            modelRequestConfig = request;
            return this;
        }

        /** 可选独立向量服务；省略时只启用无需 embedding 的持久变量/消息存储。 */
        public Builder embedding(String modelName, String baseUrl, String apiKey, int dimension) {
            if (modelName == null || modelName.isBlank() || baseUrl == null || baseUrl.isBlank()
                    || dimension <= 0) {
                throw new IllegalArgumentException("Embedding requires modelName, baseUrl and a positive dimension");
            }
            embedding = new LinkedHashMap<>();
            embedding.put("model_name", modelName);
            embedding.put("base_url", baseUrl);
            embedding.put("api_key", apiKey);
            embedding.put("dimension", dimension);
            return this;
        }

        public LongTermMemory build() {
            if (sqlitePath == null || sqlitePath.isBlank()) {
                throw new IllegalArgumentException("Memory requires sqlitePath");
            }
            if (modelClientConfig == null || modelRequestConfig == null) {
                throw new IllegalArgumentException("Memory requires an extraction model");
            }
            String clientJson;
            String requestJson;
            try {
                clientJson = BridgeMappers.SNAKE.writeValueAsString(modelClientConfig);
                requestJson = BridgeMappers.SNAKE.writeValueAsString(modelRequestConfig);
            } catch (Exception failure) {
                throw new IllegalArgumentException("Failed to serialize memory model configuration");
            }
            Map<String, Object> config = new LinkedHashMap<>();
            config.put("sqlite_path", sqlitePath);
            if (embedding != null) config.put("embedding", embedding);
            return fromJson(clientJson, requestJson, GSON.toJson(config));
        }
    }
}
