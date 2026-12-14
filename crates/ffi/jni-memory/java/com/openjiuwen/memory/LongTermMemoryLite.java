package com.openjiuwen.memory;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 由 Java 独立持有的 lite 长期记忆句柄（0.2.0 起 AAR 的唯一引擎面）。
 *
 * <p>lite 引擎只保留快链路子集：{@link #write} 只走规则抽取（指令门控 +
 * 词典匹配，零模型），产出三元组记录经宿主存储适配器
 * {@link MemoryStorageAdapter} 持久化；{@link #recall} 是 K-V 直查与
 * 句子向量召回两路合并。记录的改/删必须经本类的 {@link #updateRecord} /
 * {@link #deleteRecord}（保证进程内向量索引与宿主表一致），宿主直接改表
 * 会导致召回脏数据。</p>
 *
 * <p>userId 是唯一的用户维度（scope 维度已删除）：写入、召回、更新与
 * 删除全部按 userId 隔离，向量召回只在该用户的句子上检索。</p>
 *
 * <p>在 Android 上请在工作线程中创建和使用。一个记忆实例可由多个 Agent
 * 共享。关闭时仅释放 Java 所持有的 native 句柄；已绑定的 Agent 持有独立
 * 引用，可继续使用。</p>
 */
public final class LongTermMemoryLite implements AutoCloseable {
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();
    private final String memoryId;
    private boolean closed;

    private LongTermMemoryLite(String memoryId) {
        this.memoryId = memoryId;
    }

    /** 创建宿主存储模式的构建器（存储适配器必选）。 */
    public static Builder builder() {
        return new Builder();
    }

    /**
     * 写入一批消息并做规则快链路抽取（指令门控 + 词典匹配，零模型）。
     *
     * <p>命中并校验通过的三元组按 (subject, relation) upsert 到该用户的
     * 宿主表记录，返回 {@code records}（引擎校验通过的候选记录）、{@code sentences}
     * （与之一一对应的拼装句）与 {@code rejected}（被词典防线拒绝的信息段）。
     * 当前批 user 消息无显式记忆指令时短路为空结果。</p>
     */
    public synchronized Map<String, Object> write(
            List<Map<String, Object>> messages, String userId) {
        requireOpen();
        requireText(userId, "userId");
        if (messages == null) {
            throw new IllegalArgumentException("messages must not be null");
        }
        for (Map<String, Object> message : messages) {
            if (message == null || !(message.get("role") instanceof String)) {
                throw new IllegalArgumentException("Each message requires a string role");
            }
        }
        return checkedMap(invoke("write", fields(
                "messages", messages, "user_id", userId)));
    }

    /**
     * 写入结构化记录或用户文本。非空 records 优先，每条记录包含字符串字段
     * subject、relation、object。records 为空或 null 时，query 须为非空白用户文本，
     * 并按快链路配置执行抽取。返回 records、sentences 和 rejected。
     *
     * @throws IllegalArgumentException userId 为空白，或两种写入输入均未提供
     * @throws IllegalStateException 引擎已关闭或原生写入失败
     */
    public synchronized Map<String, Object> write(
            String userId, String query, List<? extends Map<String, ?>> records) {
        requireOpen();
        requireText(userId, "userId");
        if (records != null && !records.isEmpty()) {
            return checkedMap(invoke("write", fields("user_id", userId, "records", records)));
        }
        requireText(query, "query");
        return checkedMap(invoke("write", fields("user_id", userId, "query", query)));
    }

    /**
     * 召回该用户的记忆：K-V 直查（{@code variables} 变量视图 +
     * {@code records} 全量记录）与 query 句子向量 top-k（{@code vector_hits}）
     * 两路合并。向量路只在该用户的句子上检索。
     *
     * <p>{@code query} 为 null 或空白时只做直查；未配置 embedding 回调时
     * 向量路自动为空。</p>
     */
    public synchronized Map<String, Object> recall(
            String userId, String query, int topK, double threshold) {
        requireOpen();
        requireText(userId, "userId");
        if (topK < 1 || topK > 100) {
            throw new IllegalArgumentException("topK must be in 1..100");
        }
        if (!Double.isFinite(threshold)) {
            throw new IllegalArgumentException("threshold must be finite");
        }
        Map<String, Object> request = fields("user_id", userId,
                "top_k", topK, "threshold", threshold);
        if (query != null && !query.isBlank()) {
            request.put("query", query);
        }
        return checkedMap(invoke("recall", request));
    }

    /**
     * 更新（或创建）一条三元组的值；新值经与写入侧同一份词典校验/归一，
     * 非法值抛异常（不静默落库脏记录）。返回归一后的 {@code record} 与
     * 新拼装句 {@code sentence}。
     */
    public synchronized Map<String, Object> updateRecord(
            String userId, String subject, String relation, String newObject) {
        requireOpen();
        requireText(userId, "userId");
        requireText(subject, "subject");
        requireText(relation, "relation");
        requireText(newObject, "newObject");
        return checkedMap(invoke("update_record", fields(
                "user_id", userId,
                "subject", subject, "relation", relation, "new_object", newObject)));
    }

    /** 删除该用户单条 (subject, relation) 记录；返回受影响的记录数（0 或 1）。 */
    public synchronized long deleteRecord(
            String userId, String subject, String relation) {
        requireOpen();
        return deleteCount(invoke("delete_record", fields(
                "user_id", userId,
                "subject", subject, "relation", relation)));
    }

    /** 删除该用户的全部记录（含向量桶）；返回受影响的记录数。 */
    public synchronized long deleteUserRecords(String userId) {
        requireOpen();
        return deleteCount(invoke("delete_user_records", fields("user_id", userId)));
    }

    /** 返回不透明原生句柄。 */
    public synchronized String nativeHandle() {
        requireOpen();
        return memoryId;
    }

    /** 返回此 Java 句柄是否已经关闭。 */
    public synchronized boolean isClosed() {
        return closed;
    }

    /** 不删除宿主表数据；只释放开发者持有的句柄。 */
    @Override
    public synchronized void close() {
        if (closed) return;
        checked(JniLongTermMemoryLite.destroy(memoryId));
        closed = true;
    }

    private void requireOpen() {
        if (closed) throw new IllegalStateException("LongTermMemoryLite is closed");
    }

    private String invoke(String operation, Map<String, Object> values) {
        requireOpen();
        requireText((String) values.get("user_id"), "userId");
        if (values.containsKey("subject")) {
            requireText((String) values.get("subject"), "subject");
        }
        if (values.containsKey("relation")) {
            requireText((String) values.get("relation"), "relation");
        }
        Map<String, Object> request = new LinkedHashMap<>();
        request.put("operation", operation);
        request.putAll(values);
        return JniLongTermMemoryLite.operate(memoryId, GSON.toJson(request));
    }

    private static long deleteCount(String json) {
        Map<String, Object> result = checkedMap(json);
        Object deleted = result.get("deleted");
        if (!(deleted instanceof Number)) {
            throw new IllegalStateException("Native memory response missing 'deleted'");
        }
        return ((Number) deleted).longValue();
    }

    private static void requireText(String value, String name) {
        if (value == null || value.isBlank()) {
            throw new IllegalArgumentException(name + " must not be blank");
        }
    }

    private static Map<String, Object> fields(Object... values) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (int i = 0; i < values.length; i += 2) result.put((String) values[i], values[i + 1]);
        return result;
    }

    private static Map<String, Object> checked(String json) {
        Map<String, Object> result = GSON.fromJson(json, Map.class);
        if (result == null) throw new IllegalStateException("Missing native memory response");
        if ("error".equals(result.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(result.get("message")));
        }
        return result;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checkedMap(String json) {
        Map<String, Object> result = checked(json);
        if (!(result instanceof LinkedHashMap) && !(result instanceof Map)) {
            throw new IllegalStateException("Native memory response must be an object");
        }
        return result;
    }

    /** lite 引擎构建器：宿主存储适配器必选，embedding 回调可选。 */
    public static final class Builder {
        private MemoryStorageAdapter storageAdapter;
        private MemoryStorageOptions storageOptions;
        private String hostEmbeddingProviderId;

        private Builder() {}

        /** 宿主接管存储模式（唯一的持久化形态）：记录经适配器进入调用方自己的表。 */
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

        /**
         * 使用已注册的宿主 embedding 回调（句子向量召回路）；须先调用
         * {@link JniEmbeddingProvider#register(String, int, JniEmbeddingProvider.HostEmbeddingCall)}。
         * 缺省时向量召回关闭（K-V 直查仍可用）。
         */
        public Builder hostEmbedding(String providerId) {
            if (providerId == null || providerId.isBlank()) {
                throw new IllegalArgumentException("hostEmbedding requires a non-blank providerId");
            }
            this.hostEmbeddingProviderId = providerId.trim();
            return this;
        }

        /**
         * 校验配置并同步创建原生资源；在 Android 上应在工作线程调用。
         *
         * <p>引擎构造期做三件事：契约版本握手（v4）、快链路词典装配、
         * （有 embedding 回调时）从宿主表全量重建句子向量索引。</p>
         */
        public LongTermMemoryLite build() {
            if (storageAdapter == null) {
                throw new IllegalArgumentException(
                        "LongTermMemoryLite requires storage(adapter, options); host storage is the only persistence backend");
            }
            Map<String, Object> options = new LinkedHashMap<>();
            options.put("allow_create_tables", storageOptions.allowCreateTables());
            if (hostEmbeddingProviderId != null) {
                Map<String, Object> host = new LinkedHashMap<>();
                host.put("provider_id", hostEmbeddingProviderId);
                options.put("host_embedding", host);
            }
            String fastPath = storageOptions.fastPathJson();
            if (fastPath != null && !fastPath.isBlank()) {
                options.put("fast_path", requireObject(fastPath, "fast_path"));
            }
            Map<String, Object> result = checked(JniLongTermMemoryLite.createWithStorage(
                    GSON.toJson(options), storageAdapter));
            Object id = result.get("memory_id");
            if (!(id instanceof String) || ((String) id).isBlank()) {
                throw new IllegalStateException("Native memory creation did not return a handle");
            }
            return new LongTermMemoryLite((String) id);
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
    }
}
