package com.openjiuwen.core.singleagent;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniLLMAgent;
import java.util.Map;

/**
 * Application agent backed by Rust LLMAgent, LLMController and LongTermMemory.
 *
 * <p>memoryJson contains sqlite_path and embedding {model_name, base_url,
 * api_key, dimension}. SQLite preserves variables, messages and memory
 * payloads. The default vector index is process-local and is rebuilt from
 * those durable payloads when a new agent opens the same SQLite file. An empty
 * search query reads persisted diagnostics and variables without calling the
 * embedding service.</p>
 *
 * <p>invoke schedules background memory extraction. Call waitForMemory before
 * checking recall or durability. All methods block; use a worker thread on
 * Android. A supplied Session selects its ID; native state and checkpoint
 * lifecycle remain owned by the Rust agent.</p>
 */
public final class LLMAgent implements AutoCloseable {
    /** Memory 的装配入口：直接调用 Rust set_memory，或注册专用 Memory Rail。 */
    public enum MemoryAssembly {
        DIRECT("direct"),
        RAIL("rail");

        private final String configValue;

        MemoryAssembly(String configValue) { this.configValue = configValue; }
    }

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();
    private final JniLLMAgent nativeAgent;
    private boolean destroyed;

    public LLMAgent(String configJson, String memoryJson) {
        this(configJson, memoryJson, MemoryAssembly.DIRECT);
    }

    /**
     * 使用调用方提供的 Memory 配置显式选择装配方式。两种方式使用相同的
     * SQLite、用户隔离、召回和异步写入行为；不会创建第二套 Memory。
     */
    public LLMAgent(String configJson, String memoryJson, MemoryAssembly assembly) {
        if (configJson == null || memoryJson == null) {
            throw new IllegalArgumentException("Agent and memory configurations are required");
        }
        nativeAgent = new JniLLMAgent(configJson, withMemoryAssembly(memoryJson, assembly));
    }

    // 只向原配置增加装配选项；解析错误不携带原始 JSON，以免泄露 API Key。
    static String withMemoryAssembly(String memoryJson, MemoryAssembly assembly) {
        if (assembly == null) throw new IllegalArgumentException("Memory assembly is required");
        JsonElement value;
        try {
            value = GSON.fromJson(memoryJson, JsonElement.class);
        } catch (RuntimeException error) {
            throw new IllegalArgumentException("Invalid memory config JSON");
        }
        if (value == null || !value.isJsonObject()) {
            throw new IllegalArgumentException("Memory configuration must be a JSON object");
        }
        JsonObject config = value.getAsJsonObject();
        config.addProperty("assembly_mode", assembly.configValue);
        return GSON.toJson(config);
    }

    public synchronized Map<String, Object> invoke(Map<String, Object> inputs, Session session) {
        requireOpen();
        if (inputs == null) throw new IllegalArgumentException("inputs are required");
        String id = session == null ? null : session.getSessionId();
        return checked(nativeAgent.invoke(GSON.toJson(inputs), id));
    }

    public Map<String, Object> invoke(Map<String, Object> inputs) {
        return invoke(inputs, null);
    }

    public synchronized void waitForMemory() {
        requireOpen();
        checked(nativeAgent.waitForMemory());
    }

    public synchronized Map<String, Object> searchMemory(String query, String userId, String scopeId, int limit) {
        requireOpen();
        if (userId == null || scopeId == null || limit < 1 || limit > 1000) {
            throw new IllegalArgumentException("userId, scopeId and limit in 1..1000 are required");
        }
        return checked(nativeAgent.searchMemory(query == null ? "" : query, userId, scopeId, limit));
    }

    public synchronized void destroy() {
        if (!destroyed) {
            destroyed = true;
            checked(nativeAgent.destroy());
        }
    }

    @Override public void close() { destroy(); }

    private void requireOpen() {
        if (destroyed) throw new IllegalStateException("LLMAgent has been destroyed");
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checked(String json) {
        Map<String, Object> value;
        try {
            value = GSON.fromJson(json, Map.class);
        } catch (RuntimeException error) {
            throw new IllegalStateException("Invalid native LLMAgent response");
        }
        if (value == null) throw new IllegalStateException("Missing native LLMAgent response");
        if ("error".equals(value.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(value.get("message")));
        }
        return value;
    }
}
