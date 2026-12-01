package com.openjiuwen.memory;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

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
    private boolean closed;

    private LongTermMemory(String memoryId) {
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
        String backend = "in_memory";
        if (memory.has("backend")) {
            JsonElement backendValue = memory.get("backend");
            if (backendValue == null || !backendValue.isJsonPrimitive()
                    || !backendValue.getAsJsonPrimitive().isString()) {
                throw new IllegalArgumentException("Memory backend must be in_memory");
            }
            backend = backendValue.getAsString();
        }
        if ("sqlite".equals(backend)) {
            // store-sqlite 已随商用窄面出图：给出明确失败（原生侧同一语义拒绝）。
            throw new IllegalArgumentException(
                    "sqlite backend (store-sqlite) is not compiled into this AAR; use builder().storage(adapter, options)");
        } else if (!"in_memory".equals(backend) && !"in-memory".equals(backend)) {
            throw new IllegalArgumentException("Memory backend must be in_memory");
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

    /**
     * 返回供跨 .so Rail 装配此记忆资源使用的引擎桥接信息（JSON：借用指针、
     * vector 开关、构建指纹与 core 版本）。
     *
     * <p>仅限 core AAR 的 {@code ReActAgentMemoryRail} 装配路径内部使用：
     * 指针为借用语义，由 memory 侧侧表托管并在 {@link #close()} 时统一释放，
     * 调用方不得缓存或跨 {@code close()} 复用返回值。</p>
     */
    public synchronized String nativeEngineInfo() {
        requireOpen();
        return JniLongTermMemory.engineInfo(memoryId);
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
        JsonElement serialized = GSON.toJsonTree(messages);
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
        for (String key : new String[] {"id", "type", "name", "arguments"}) {
            JsonElement value = object.get(key);
            if (value == null || ("id".equals(key) && value.isJsonNull())) {
                continue;
            }
            if (!value.isJsonPrimitive() || !value.getAsJsonPrimitive().isString()) {
                throw new IllegalArgumentException("Tool call " + key + " must be a string");
            }
        }
        JsonElement index = object.get("index");
        if (index == null || index.isJsonNull()) {
            return;
        }
        if (!index.isJsonPrimitive() || !index.getAsJsonPrimitive().isNumber()) {
            throw new IllegalArgumentException("Tool call index must be a number");
        }
        long number = index.getAsBigDecimal().longValueExact();
        if (number < 0 || number > 0xffffffffL) {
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
         {
            value = GSON.fromJson(json, JsonElement.class);
        } 
        if (value == null || !value.isJsonObject()) {
            throw new IllegalArgumentException("The " + name + " configuration must be a JSON object");
        }
        return value.getAsJsonObject();
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checked(String json) {
        Map<String, Object> result;
         {
            result = GSON.fromJson(json, Map.class);
        } 
        if (result == null) throw new IllegalStateException("Missing native memory response");
        if ("error".equals(result.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(result.get("message")));
        }
        return result;
    }

    private static Object checkedValue(String json) {
        JsonElement value;
         {
            value = GSON.fromJson(json, JsonElement.class);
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
        // 本 AAR 为商用窄面（memory-longterm + models-custom 两刀）：
        // SQLite 后端与 HTTP embedding 不在面内——sqlitePath 在 build() 的
        // Java 预检即抛 IllegalArgumentException（fail-fast），embedding 透传
        // 到 native 以 ConfigError 拒绝；两者错误信息均指明替代方案——
        // 存储走 storage(adapter)（宿主表）或 inMemory()（进程内），
        // 向量走 hostEmbedding(...) 回调。
        // backend null = 未显式选择后端（JSON 路径缺省 in_memory；storage
        // 模式与「未选择」兼容，与「显式 inMemory()」区分开）。
        private String backend;
        private String sqlitePath;
        private String modelClientJson;
        private String modelRequestJson;
        private Map<String, Object> embedding;
        private String hostEmbeddingProviderId;
        // 宿主接管存储模式（storage(...)）：唯一的持久化模式（窄面下
        // sqlitePath 已不可用）。
        private MemoryStorageAdapter storageAdapter;
        private MemoryStorageOptions storageOptions;
        // K-V 规则快链路配置（fast_path 段 JSON 文本）：null/空白 = 不启用。
        // 宿主存储模式经 MemoryStorageOptions.Builder.fastPath(...) 配置。
        private String fastPathJson;

        private Builder() {}

        /** 使用进程内 KV、向量及进程内消息存储；最后一个原生引用释放后数据不保留。 */
        public Builder inMemory() {
            backend = "in_memory";
            sqlitePath = null;
            return this;
        }

        /**
         * 选择 SQLite 后端。<b>本 AAR（商用窄面）不编译 store-sqlite</b>：
         * build() 的 Java 预检即抛 {@code IllegalArgumentException}（错误信息
         * 指明替代）。持久化请改用
         * {@link #storage(MemoryStorageAdapter, MemoryStorageOptions)}（宿主
         * 存储模式，经 {@code MemoryStorageAdapter} 读写调用方自己的表）。
         */
        public Builder sqlitePath(String sqlitePath) {
            // 最后一次选择的存储方式生效，与 inMemory() 保持对称。
            backend = "sqlite";
            this.sqlitePath = sqlitePath;
            return this;
        }

        /**
         * 配置记忆抽取模型（JSON 形态，等价于主线门面的
         * {@code model(ModelClientConfig, ModelRequestConfig)}——本桥不携带
         * 主线的 schema 类，配置串与主线 fromJson 完全同构）。
         * 可以与 Agent 的对话模型分别配置。
         */
        public Builder model(String modelClientJson, String modelRequestJson) {
            if (modelClientJson == null || modelClientJson.isBlank()
                    || modelRequestJson == null || modelRequestJson.isBlank()) {
                throw new IllegalArgumentException("Memory model client and request JSON are required");
            }
            this.modelClientJson = modelClientJson;
            this.modelRequestJson = modelRequestJson;
            return this;
        }

        /**
         * 配置可选的独立 HTTP 向量服务。<b>本 AAR（商用窄面）不编译
         * store-net</b>：build() 将被 native 以 ConfigError 拒绝。向量请改用
         * {@link #hostEmbedding(String)}（宿主回调；云端向量化可在宿主侧包
         * HTTP 实现为 {@code JniEmbeddingProvider.HostEmbeddingCall} 回调，
         * AAR 保持零网络依赖）。
         */
        public Builder embedding(String modelName, String baseUrl, String apiKey, int dimension) {
            boolean missingModelName = modelName == null || modelName.isBlank();
            boolean missingBaseUrl = baseUrl == null || baseUrl.isBlank();
            if (missingModelName || missingBaseUrl || dimension <= 0) {
                throw new IllegalArgumentException("Embedding requires modelName, baseUrl and a positive dimension");
            }
            embedding = new LinkedHashMap<>();
            embedding.put("model_name", modelName);
            embedding.put("base_url", baseUrl);
            embedding.put("api_key", apiKey);
            embedding.put("dimension", dimension);
            return this;
        }

        /**
         * 使用已注册的宿主 embedding 回调；须先调用
         * {@link JniEmbeddingProvider#register(String, int, JniEmbeddingProvider.HostEmbeddingCall)}。
         * 与网络 {@code embedding(...)} 互斥，冲突由原生配置校验拒绝。
         */
        public Builder hostEmbedding(String providerId) {
            if (providerId == null || providerId.isBlank()) {
                throw new IllegalArgumentException("hostEmbedding requires a non-blank providerId");
            }
            hostEmbeddingProviderId = providerId.trim();
            return this;
        }

        /**
         * K-V 规则快链路配置（写入侧规则短路：指令门控 + 词典规则抽取，
         * {@code fast_path} 段 JSON 文本，含开关与词典资产）。null/空白 =
         * 不启用；内容非法在创建期抛出（词典是核心配置资产，fail-fast）。
         * 宿主存储模式（{@code storage(...)}）改用
         * {@link MemoryStorageOptions.Builder#fastPath(String)}。
         */
        public Builder fastPath(String fastPathJson) {
            if (fastPathJson != null && fastPathJson.isBlank()) {
                throw new IllegalArgumentException("fastPath must be a non-blank JSON object when provided");
            }
            this.fastPathJson = fastPathJson;
            return this;
        }

        /**
         * 宿主接管存储模式：所有持久化读写经 {@code adapter} 进入调用方
         * 自己的 SQLite 表（AAR 不建表、不执行宿主 SQL）。
         *
         * <p>与 {@link #sqlitePath(String)} / {@link #inMemory()} 互斥；
         * 该模式下配置 {@code embedding(...)} 或 {@code hostEmbedding(...)}
         * 可选（省略即纯变量/消息）。
         * 选项的 {@code allowCreateTables} 只控制适配器初始化行为，
         * 见 {@link MemoryStorageOptions}。</p>
         */
        public Builder storage(MemoryStorageAdapter adapter, MemoryStorageOptions options) {
            if (adapter == null) {
                throw new IllegalArgumentException("The storage adapter must not be null");
            }
            if (options == null) {
                throw new IllegalArgumentException("The storage options must not be null");
            }
            this.storageAdapter = adapter;
            this.storageOptions = options;
            return this;
        }

        /** 校验配置并同步创建原生资源；在 Android 上应在工作线程调用。 */
        public LongTermMemory build() {
            if (modelClientJson == null || modelRequestJson == null) {
                throw new IllegalArgumentException("Memory requires an extraction model");
            }
            if (embedding != null && hostEmbeddingProviderId != null) {
                throw new IllegalArgumentException(
                        "embedding(...) cannot be combined with hostEmbedding(...)");
            }
            return storageAdapter != null ? buildWithStorage() : buildWithDefaultBackend();
        }

        /**
         * 宿主接管存储模式：校验互斥配置后，用调用方的 storage 适配器创建原生资源。
         *
         * @return 新建的长期记忆门面
         */
        private LongTermMemory buildWithStorage() {
            // 宿主模式与显式后端选择互斥：未选择（null）即默认走宿主存储。
            if (backend != null) {
                throw new IllegalArgumentException(
                        "storage(...) cannot be combined with sqlitePath(...) or inMemory()");
            }
            if (fastPathJson != null) {
                throw new IllegalArgumentException(
                        "fastPath(String) is for the default backends; use MemoryStorageOptions.fastPath(...) in storage mode");
            }
            Map<String, Object> options = new LinkedHashMap<>();
            options.put("allow_create_tables", storageOptions.allowCreateTables());
            if (embedding != null) options.put("embedding", embedding);
            if (hostEmbeddingProviderId != null) {
                options.put("host_embedding", hostEmbeddingJson());
            }
            String storageFastPath = storageOptions.fastPathJson();
            if (storageFastPath != null && !storageFastPath.isBlank()) {
                options.put("fast_path", requireObject(storageFastPath, "fast_path"));
            }
            Map<String, Object> result = checked(JniLongTermMemory.createWithStorage(
                    modelClientJson, modelRequestJson, GSON.toJson(options), storageAdapter));
            Object id = result.get("memory_id");
            if (!(id instanceof String) || ((String) id).isBlank()) {
                throw new IllegalStateException("Native memory creation did not return a handle");
            }
            return new LongTermMemory((String) id);
        }

        /**
         * 默认后端模式：组装 backend / 向量 / 规则快链路配置，委托 {@code fromJson} 创建。
         *
         * @return 新建的长期记忆门面
         */
        private LongTermMemory buildWithDefaultBackend() {
            if ("sqlite".equals(backend)) {
                // store-sqlite 不在商用窄面：与 fromJson 同语义的明确失败。
                throw new IllegalArgumentException(
                        "sqlite backend (store-sqlite) is not compiled into this AAR; use builder().storage(adapter, options)");
            }
            Map<String, Object> config = new LinkedHashMap<>();
            config.put("backend", backend == null ? "in_memory" : backend);
            if (sqlitePath != null) config.put("sqlite_path", sqlitePath);
            if (embedding != null) config.put("embedding", embedding);
            if (hostEmbeddingProviderId != null) {
                config.put("host_embedding", hostEmbeddingJson());
            }
            if (fastPathJson != null && !fastPathJson.isBlank()) {
                config.put("fast_path", requireObject(fastPathJson, "fast_path"));
            }
            return fromJson(modelClientJson, modelRequestJson, GSON.toJson(config));
        }

        private Map<String, Object> hostEmbeddingJson() {
            Map<String, Object> host = new LinkedHashMap<>();
            host.put("provider_id", hostEmbeddingProviderId);
            return host;
        }
    }

    private static String asString(Object value) {
        if (!(value instanceof String s)) {
            throw new IllegalStateException("asString() returned no value");
        }
        return s;
    }
}
