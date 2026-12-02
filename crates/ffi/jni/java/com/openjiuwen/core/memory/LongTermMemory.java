package com.openjiuwen.core.memory;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.jni.JniLongTermMemory;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 由 Java 独立持有的 Rust 长期记忆句柄。
 *
 * <p>在 Android 上请在工作线程中创建和使用。一个记忆实例可由多个 Agent 共享。
 * 关闭时仅释放 Java 所持有的 native 句柄；已绑定的 Agent 持有独立引用，可继续使用。</p>
 */
public final class LongTermMemory implements AutoCloseable {
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();
    private final String memoryId;
    // 以下两处为包级可见：同包测试需要构造「未绑定原生后端」的实例并模拟已关闭状态，
    // 包内可见即可满足测试，无需反射提升可访问性。
    boolean closed;

    LongTermMemory(String memoryId) {
        this.memoryId = memoryId;
    }

    /** 创建显式选择存储后端和抽取模型的构建器。 */
    public static Builder builder() {
        return new Builder();
    }

    /** 为已经使用 JSON 保存模型配置的应用提供创建入口。 */
    public static LongTermMemory fromJson(String modelClientJson, String modelRequestJson, String memoryJson) {
        requireObject(modelClientJson, "model client");
        requireObject(modelRequestJson, "model request");
        JsonObject memory = requireObject(memoryJson, "memory");
        String backend = "sqlite";
        if (memory.has("backend")) {
            JsonElement backendValue = memory.get("backend");
            if (backendValue == null || !backendValue.isJsonPrimitive()
                    || !backendValue.getAsJsonPrimitive().isString()) {
                throw new IllegalArgumentException("Memory backend must be sqlite or in_memory");
            }
            backend = backendValue.getAsString();
        }
        if ("sqlite".equals(backend)) {
            JsonElement path = memory.get("sqlite_path");
            if (path == null || !path.isJsonPrimitive() || !path.getAsJsonPrimitive().isString()
                    || path.getAsString().isBlank()) {
                throw new IllegalArgumentException("Memory requires sqlite_path");
            }
        } else if (!"in_memory".equals(backend) && !"in-memory".equals(backend)) {
            throw new IllegalArgumentException("Memory backend must be sqlite or in_memory");
        }
        else {
            // 其余情况不处理
        }
        Map<String, Object> result = checked(JniLongTermMemory.create(
                modelClientJson, modelRequestJson, memoryJson));
        Object id = result.get("memory_id");
        if (!(id instanceof String) || ((String) id).isBlank()) {
            throw new IllegalStateException("Native memory creation did not return a handle");
        }
        return new LongTermMemory((String) id);
    }

    /** 查询记忆、变量及总数；未配置 embedding 时记忆检索结果为空。 */
    public synchronized Map<String, Object> searchMemory(String query, String userId, String scopeId, int limit) {
        requireOpen();
        requireText(userId, "userId");
        requireScope(scopeId);
        requireLimit(limit, "limit");
        return checked(JniLongTermMemory.search(memoryId, query == null ? "" : query, userId, scopeId, limit));
    }

    /** 检索非摘要记忆，包括用户画像、语义记忆和情景记忆。 */
    public synchronized List<Map<String, Object>> searchUserMemory(
            String query, String userId, String scopeId, int limit, double threshold) {
        requireOpen();
        requireSearch(limit, threshold);
        return checkedList(invoke("search_user_mem", fields(new Object[] {
                "query", query == null ? "" : query, "user_id", userId,
                "scope_id", scopeId, "num", limit, "threshold", threshold})));
    }

    /** 根据用户和 scope 检索对话摘要。 */
    public synchronized List<Map<String, Object>> searchHistorySummary(
            String query, String userId, String scopeId, int limit, double threshold) {
        requireOpen();
        requireSearch(limit, threshold);
        return checkedList(invoke("search_user_history_summary", fields(new Object[] {
                "query", query == null ? "" : query, "user_id", userId,
                "scope_id", scopeId, "num", limit, "threshold", threshold})));
    }

    /** 按页列出记忆，页码从 1 开始；memoryType 为 null 时不按类型筛选。 */
    public synchronized List<Map<String, Object>> listMemories(
            String userId, String scopeId, int pageSize, int pageIndex, String memoryType) {
        requireOpen();
        requireLimit(pageSize, "pageSize");
        if (pageIndex < 1) throw new IllegalArgumentException("pageIndex must be at least 1");
        Map<String, Object> request = fields(new Object[] {"user_id", userId, "scope_id", scopeId,
                "page_size", pageSize, "page_idx", pageIndex});
        if (memoryType != null) request.put("memory_type", memoryType);
        return checkedList(invoke("get_user_mem_by_page", request));
    }

    /** 返回用户在指定 scope 下的用户画像片段数；超过 int 范围时抛出异常。 */
    public synchronized int userMemoryTotal(String userId, String scopeId) {
        Number total = checkedValue(invoke("user_mem_total_num",
                fields(new Object[] {"user_id", userId, "scope_id", scopeId}))) instanceof Number n ? n : null;
        return Math.toIntExact(total.longValue());
    }

    /** names 为 null 时读取全部变量，否则仅读取指定变量。 */
    public synchronized Map<String, Object> getVariables(
            String userId, String scopeId, List<String> names) {
        Map<String, Object> request = fields(new Object[] {"user_id", userId, "scope_id", scopeId});
        if (names != null) request.put("names", names);
        return checkedMap(invoke("get_variables", request));
    }

    /** 更新已有变量；不存在的变量不会被创建。 */
    public synchronized void updateVariables(String userId, String scopeId, Map<String, String> values) {
        checkedMap(invoke("update_variables", fields(new Object[] {"user_id", userId, "scope_id", scopeId,
                "variables", values})));
    }

    /** 按名称删除变量；不存在的名称不会导致失败。 */
    public synchronized void deleteVariables(String userId, String scopeId, List<String> names) {
        checkedMap(invoke("delete_variables", fields(new Object[] {"user_id", userId, "scope_id", scopeId,
                "names", names})));
    }

    /** 更新指定记忆的正文；记忆不存在时不执行写入。 */
    public synchronized void updateMemory(String memId, String userId, String scopeId, String content) {
        checkedMap(invoke("update_mem_by_id", fields(new Object[] {"mem_id", memId, "memory", content,
                "user_id", userId, "scope_id", scopeId})));
    }

    /** 按用户、scope 和记忆 ID 删除一条记忆。 */
    public synchronized void deleteMemory(String memId, String userId, String scopeId) {
        checkedMap(invoke("delete_mem_by_id", fields(new Object[] {"mem_id", memId, "user_id", userId,
                "scope_id", scopeId})));
    }

    /** 删除用户在指定 scope 下的全部记忆。 */
    public synchronized void deleteUserMemory(String userId, String scopeId) {
        checkedMap(invoke("delete_mem_by_user_id", fields(new Object[] {"user_id", userId, "scope_id", scopeId})));
    }

    /** 删除指定 scope 下所有用户的记忆；调用前应完成授权校验并记录审计信息。 */
    public synchronized void deleteScopeMemory(String scopeId) {
        checkedMap(invoke("delete_mem_by_scope", fields(new Object[] {"scope_id", scopeId})));
    }

    /** 按原始对话顺序返回当前会话最近的消息，limit 范围为 1..1000。 */
    public synchronized List<Map<String, Object>> recentMessages(
            String userId, String scopeId, String sessionId, int limit) {
        requireOpen();
        requireLimit(limit, "limit");
        return checkedList(invoke("get_recent_messages", fields(new Object[] {"user_id", userId,
                "scope_id", scopeId, "session_id", sessionId, "num", limit})));
    }

    /** 删除用户在指定 scope 下所有会话的消息历史。 */
    public synchronized void deleteMessages(String userId, String scopeId) {
        checkedMap(invoke("delete_messages_by_user_and_scope",
                fields(new Object[] {"user_id", userId, "scope_id", scopeId})));
    }

    /** 写入消息并可选地生成记忆；timestamp 按 RFC 3339 格式传递。 */
    /** 写入消息的入参。 */
    public record AddMessagesSpec(List<Map<String, Object>> messages, Map<String, Object> agentConfig,
            String userId, String scopeId, String sessionId, Instant timestamp,
            boolean generateMemory, int historyMessageCount) {
    }

    public synchronized Map<String, Object> addMessages(AddMessagesSpec spec) {
        List<Map<String, Object>> messages = spec.messages();
        Map<String, Object> agentConfig = spec.agentConfig();
        String userId = spec.userId();
        String scopeId = spec.scopeId();
        String sessionId = spec.sessionId();
        Instant timestamp = spec.timestamp();
        boolean generateMemory = spec.generateMemory();
        int historyMessageCount = spec.historyMessageCount();
        requireOpen();
        if (historyMessageCount < 0) {
            throw new IllegalArgumentException("historyMessageCount must be non-negative");
        }
        requireMessages(messages);
        Map<String, Object> request = fields(new Object[] {"messages", messages, "user_id", userId,
                "scope_id", scopeId, "session_id", sessionId, "gen_mem", generateMemory,
                "gen_mem_with_history_msg_num", historyMessageCount});
        if (agentConfig != null) request.put("agent_config", agentConfig);
        if (timestamp != null) request.put("timestamp", timestamp.toString());
        return checkedMap(invoke("add_messages_full", request));
    }

    /** 保存 scope 配置；未设置的字段使用 Rust 配置默认值。 */
    public synchronized void setScopeConfig(String scopeId, Map<String, Object> config) {
        checkedMap(invoke("set_scope_config", fields(new Object[] {"scope_id", scopeId, "config", config})));
    }

    /** 返回已脱敏的 scope 配置；native 不会返回 API key。 */
    public synchronized Map<String, Object> getScopeConfig(String scopeId) {
        Object value = checkedValue(invoke("get_scope_config", fields(new Object[] {"scope_id", scopeId})));
        return value == null ? new LinkedHashMap<>() : castMap(value);
    }

    /** 删除 scope 配置并清理对应的配置缓存。 */
    public synchronized void deleteScopeConfig(String scopeId) {
        checkedMap(invoke("delete_scope_config", fields(new Object[] {"scope_id", scopeId})));
    }

    /** 返回供扩展 Rail 装配此记忆资源使用的不透明原生句柄。 */
    public synchronized String nativeHandle() {
        requireOpen();
        return memoryId;
    }

    /** 返回此 Java 句柄是否已经关闭。 */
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

    private String invoke(String operation, Map<String, Object> values) {
        requireOpen();
        requireScope(asString(values.get("scope_id")));
        for (String key : new String[] {"user_id", "session_id", "mem_id"}) {
            if (values.containsKey(key)) requireText(asString(values.get(key)), key);
        }
        Map<String, Object> request = new LinkedHashMap<>();
        request.put("operation", operation);
        // values 在上方已被解引用，这里不可能为 null。
        request.putAll(values);
        return JniLongTermMemory.operate(memoryId, GSON.toJson(request));
    }

    private static void requireText(String value, String name) {
        if (value == null || value.isBlank()) {
            throw new IllegalArgumentException(name + " must not be blank");
        }
    }

    private static void requireScope(String scopeId) {
        requireText(scopeId, "scopeId");
        if (scopeId.contains("/") || scopeId.codePointCount(0, scopeId.length()) > 128) {
            throw new IllegalArgumentException("Invalid scopeId format");
        }
    }

    private static void requireLimit(int limit, String name) {
        if (limit < 1 || limit > 1000) {
            throw new IllegalArgumentException(name + " must be in 1..1000");
        }
    }

    private static void requireSearch(int limit, double threshold) {
        requireLimit(limit, "limit");
        if (!Double.isFinite(threshold)) {
            throw new IllegalArgumentException("threshold must be finite");
        }
    }

    /** 先检查消息必要字段；完整 JSON 结构仍由 Rust BaseMessage 反序列化校验。 */
    private static void requireMessages(List<Map<String, Object>> messages) {
        if (messages == null) throw new IllegalArgumentException("messages must not be null");
        for (Map<String, Object> message : messages) {
            if (message == null || !(message.get("role") instanceof String)) {
                throw new IllegalArgumentException("Each message requires a string role");
            }
            for (String key : new String[] {"name", "tool_call_id", "reasoning_content"}) {
                Object value = message.get(key);
                if (value != null && !(value instanceof String)) {
                    throw new IllegalArgumentException("Message " + key + " must be a string");
                }
            }
        }
        // 工具调用使用 Rust ToolCall 的扁平字段格式；在消息入库前拒绝不可解析的批次。
        JsonElement serialized;
        try {
            serialized = GSON.toJsonTree(messages);
        } catch (IllegalStateException failure) {
            throw new IllegalArgumentException("Invalid messages");
        }
        for (JsonElement message : serialized.getAsJsonArray()) {
            validateToolCalls(message);
        }
    }

    /** 校验单条消息的 tool_calls 结构；拆出来把 requireMessages 的嵌套压到 2 层内。 */
    private static void validateToolCalls(JsonElement message) {
        JsonElement calls = message.getAsJsonObject().get("tool_calls");
        if (calls == null || calls.isJsonNull()) {
            return;
        }
        if (!calls.isJsonArray()) {
            throw new IllegalArgumentException("tool_calls must be an array");
        }
        for (JsonElement call : calls.getAsJsonArray()) {
            validateToolCall(call);
        }
    }

    /** 校验单个 tool call 的字段类型与 index 范围。 */
    private static void validateToolCall(JsonElement call) {
        if (!call.isJsonObject()) {
            throw new IllegalArgumentException("Invalid tool call");
        }
        JsonObject object = call.getAsJsonObject();
        validateStringFields(object);
        validateIndex(object);
    }

    /** 校验 id/type/name/arguments 四个字段：存在时必须是字符串。 */
    private static void validateStringFields(JsonObject object) {
        for (String key : new String[] {"id", "type", "name", "arguments"}) {
            JsonElement value = object.get(key);
            if (value == null || ("id".equals(key) && value.isJsonNull())) {
                continue;
            }
            if (!value.isJsonPrimitive() || !value.getAsJsonPrimitive().isString()) {
                throw new IllegalArgumentException("Tool call " + key + " must be a string");
            }
        }
    }

    /** 校验 index 字段：允许缺失，存在时必须是 0..0xffffffff 的整数。 */
    private static void validateIndex(JsonObject object) {
        JsonElement index = object.get("index");
        if (index == null || index.isJsonNull()) {
            return;
        }
        try {
            if (!index.isJsonPrimitive() || !index.getAsJsonPrimitive().isNumber()) {
                throw new IllegalArgumentException();
            }
            long number = index.getAsBigDecimal().longValueExact();
            if (number < 0 || number > 0xffffffffL) {
                throw new IllegalArgumentException();
            }
        } catch (IllegalStateException failure) {
            throw new IllegalArgumentException("Tool call index must be an unsigned 32-bit integer");
        }
    }

    private static Map<String, Object> fields(Object[] values) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (int i = 0; i < values.length; i += 2) result.put(asString(values[i]), values[i + 1]);
        return result;
    }

    private static JsonObject requireObject(String json, String name) {
        JsonElement value;
        try {
            value = GSON.fromJson(json, JsonElement.class);
        } catch (IllegalStateException failure) {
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
        } catch (IllegalStateException failure) {
            throw new IllegalStateException("Invalid native memory response");
        }
        if (result == null) throw new IllegalStateException("Missing native memory response");
        if ("error".equals(result.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(result.get("message")));
        }
        return result;
    }

    private static Object checkedValue(String json) {
        JsonElement value;
        try {
            value = GSON.fromJson(json, JsonElement.class);
        } catch (IllegalStateException failure) {
            throw new IllegalStateException("Invalid native memory response");
        }
        if (value == null || value.isJsonNull()) {
            throw new IllegalStateException("checkedValue() returned no value");
        }
        if (value.isJsonObject() && value.getAsJsonObject().has("result_type")
                && "error".equals(value.getAsJsonObject().get("result_type").getAsString())) {
            throw new IllegalStateException(String.valueOf(value.getAsJsonObject().get("message")));
        }
        return GSON.fromJson(value, Object.class);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checkedMap(String json) {
        Object value = checkedValue(json);
        if (!(value instanceof Map)) throw new IllegalStateException("Native memory response must be an object");
        return (Map<String, Object>) value;
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> checkedList(String json) {
        Object value = checkedValue(json);
        if (!(value instanceof List)) throw new IllegalStateException("Native memory response must be an array");
        List<?> values = (List<?>) value;
        List<Map<String, Object>> result = new ArrayList<>();
        for (Object item : values) {
            if (!(item instanceof Map)) throw new IllegalStateException("Native memory array item must be an object");
            result.add((Map<String, Object>) item);
        }
        return result;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> castMap(Object value) {
        if (!(value instanceof Map)) throw new IllegalStateException("Native memory response must be an object");
        return (Map<String, Object>) value;
    }

    /** 长期记忆构建器，最后一次选择的存储后端生效。 */
    public static final class Builder {
        private String backend = "sqlite";
        private String sqlitePath;
        private ModelClientConfig modelClientConfig;
        private ModelRequestConfig modelRequestConfig;
        // 只有启用 store-net 的标准 L1 及以上档位才暴露网络 embedding 配置。
        // 设备档从生成源码中移除字段、配置方法与序列化分支，SQLite 记忆仍可独立使用。
        // ANDROID_PROFILE_BEGIN:l1
        private Map<String, Object> embedding;
        // ANDROID_PROFILE_END
        // 宿主回调 embedding：设备档起可用，不依赖 store-net。
        // ANDROID_PROFILE_BEGIN:cockipt_device
        private String hostEmbeddingProviderId;
        // ANDROID_PROFILE_END

        private Builder() {}

        /** 使用进程内 KV、向量及内存 SQLite 消息存储；最后一个原生引用释放后数据不保留。 */
        public Builder inMemory() {
            backend = "in_memory";
            sqlitePath = null;
            return this;
        }

        /** 选择 SQLite 后端，变量和消息持久化至指定路径。 */
        public Builder sqlitePath(String sqlitePath) {
            // 最后一次选择的存储方式生效，与 inMemory() 保持对称。
            backend = "sqlite";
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

        // ANDROID_PROFILE_BEGIN:l1
        /** 可选独立向量服务；仅标准 L1/L2/Full 提供，省略时保留持久变量/消息存储。 */
        public Builder embedding(String modelName, String baseUrl, String apiKey, int dimension) {
            boolean missingModel = modelName == null || modelName.isBlank();
            boolean missingBaseUrl = baseUrl == null || baseUrl.isBlank();
            if (missingModel || missingBaseUrl || dimension <= 0) {
                throw new IllegalArgumentException("Embedding requires modelName, baseUrl and a positive dimension");
            }
            embedding = new LinkedHashMap<>();
            embedding.put("model_name", modelName);
            embedding.put("base_url", baseUrl);
            embedding.put("api_key", apiKey);
            embedding.put("dimension", dimension);
            return this;
        }
        // ANDROID_PROFILE_END

        // ANDROID_PROFILE_BEGIN:cockipt_device
        /**
         * 使用已注册的宿主 embedding 回调；须先调用
         * {@link com.openjiuwen.jni.JniEmbeddingProvider#register(String, int, com.openjiuwen.jni.JniEmbeddingProvider.HostEmbeddingCall)}。
         * 与网络 {@code embedding(...)} 互斥，冲突由原生配置校验拒绝。
         */
        public Builder hostEmbedding(String providerId) {
            if (providerId == null || providerId.isBlank()) {
                throw new IllegalArgumentException("hostEmbedding requires a non-blank providerId");
            }
            hostEmbeddingProviderId = providerId.trim();
            return this;
        }
        // ANDROID_PROFILE_END

        /** 校验配置并同步创建原生资源；在 Android 上应在工作线程调用。 */
        public LongTermMemory build() {
            if ("sqlite".equals(backend) && (sqlitePath == null || sqlitePath.isBlank())) {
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
            } catch (com.fasterxml.jackson.core.JsonProcessingException | IllegalStateException failure) {
                throw new IllegalArgumentException("Failed to serialize memory model configuration");
            }
            Map<String, Object> config = new LinkedHashMap<>();
            config.put("backend", backend);
            if (sqlitePath != null) config.put("sqlite_path", sqlitePath);
            // ANDROID_PROFILE_BEGIN:l1
            if (embedding != null) config.put("embedding", embedding);
            // ANDROID_PROFILE_END
            // ANDROID_PROFILE_BEGIN:cockipt_device
            if (hostEmbeddingProviderId != null) {
                Map<String, Object> host = new LinkedHashMap<>();
                host.put("provider_id", hostEmbeddingProviderId);
                config.put("host_embedding", host);
            }
            // ANDROID_PROFILE_END
            return fromJson(clientJson, requestJson, GSON.toJson(config));
        }
    }

    private static String asString(Object value) {
        if (!(value instanceof String s)) {
            throw new IllegalStateException("asString() returned no value");
        }
        return s;
    }
}
