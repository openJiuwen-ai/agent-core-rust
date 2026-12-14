package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.LinkedHashMap;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI-backed A2A client — bridges to the Rust {@code LfA2aClient}
 * (a2a_client_lf-backed, JSON-RPC over HTTP + SSE streaming) via native
 * methods on {@code com.openjiuwen.jni}.
 *
 * <p>The invoke/stream hot path is pure Rust: the remote-agent facade drives
 * {@code LfA2aClient} in rust core (per-invoke endpoint resolved via
 * {@code A2ARemoteClient.resolveEndpointPair}). This class carries the
 * remaining cross-language data operations: client lifecycle
 * ({@code nativeCreate}/{@code destroy}), task cancel, well-known agent-card
 * discovery, and the card/URL wire-map conversions (each sinks a rust-core
 * function).
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeCreate(configJson)} — {@code {"endpoint":"...","streaming":true}}</li>
 *   <li>{@code nativeCancelTask} → cancelled Task JSON (or JSON string error)</li>
 * </ul>
 *
 * <p>Lifecycle: {@link #destroy()} (or JVM shutdown hook) drops the Rust
 * handle so the reqwest connection pool is closed.
 */
public class JniA2aClient {

    private static final Logger log = LoggerFactory.getLogger(JniA2aClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    static {
        NativeLibLoader.load();
    }

    private final long handle;
    private final String endpoint;

    public JniA2aClient(String endpoint) {
        this(endpoint, true);
    }

    public JniA2aClient(String endpoint, boolean streaming) {
        this.endpoint = endpoint;
        String cfgJson;
        try {
            Map<String, Object> cfg = new LinkedHashMap<>();
            cfg.put("endpoint", endpoint);
            cfg.put("streaming", streaming);
            cfgJson = MAPPER.writeValueAsString(cfg);
        } catch (JsonProcessingException e) {
            throw new IllegalArgumentException("Failed to serialize A2aClientConfig", e);
        }
        this.handle = nativeCreate(cfgJson);
        if (this.handle == 0) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniA2aClient.nativeCreate returned 0 (config parse failed in Rust) for endpoint: " + endpoint, null, null, java.util.Map.of());
        }
        log.debug("JniA2aClient created: endpoint='{}' handle={}", endpoint, handle);
    }

    // --- native methods (registered by Rust JNI_OnLoad) ---

    private native long nativeCreate(String configJson);
    private native String nativeCancelTask(long handle, String taskId, float timeout);
    private native void nativeDestroy(long handle);
    // Chunk G: well-known agent-card discovery (Rust owns the HTTP fetch via
    // reqwest; Java rehydrates the body into the SDK AgentCard via JsonUtil).
    // ANDROID_PROFILE_BEGIN:l2
    // core 的 discovery re-export 折叠进 a2a_remote，标准 L1 不提供该能力。
    private static native String nativeFetchAgentCard(
            String baseUrl, String path, String authHeadersJson, long timeoutSecs);
    // ANDROID_PROFILE_END
    // Chunk H: card/URL wire-map conversions (Rust owns the logic; Java thin
    // shell serializes inputs to JSON and rehydrates the result map back).
    private static native String nativeResolveServiceBaseUrl(String cardJson);
    private static native String nativeNormalizeJsonRpcUrl(String url);
    private static native String nativeFromAgentCard(String cardJson);
    private static native String nativeToA2aAgentCardMap(String cardJson, String endpoint);
    private static native String nativeAppendJsonRpcPath(String baseUrl);
    // Sinks the Java-gold A2aEventResultMerger.merge: Rust owns the full
    // merge pipeline; Java only serializes the wire-event list to JSON.
    private static native String nativeMergeRawEvents(String eventsJson);

    // --- A2A client API ---

    /**
     * Cancel a task by id ({@code tasks/cancel}). Returns {@code true} if the
     * task was cancelled or was already terminal (the server returns
     * TaskNotCancelableError, treated as already-canceled); {@code false} on
     * other failures.
     *
     * @param taskId  the A2A task id to cancel
     * @param timeout seconds (≤0 = no timeout)
     */
    public boolean cancelTask(String taskId, float timeout) {
        String json;
         {
            json = nativeCancelTask(handle, taskId, timeout);
        } 
        if (json == null || json.isEmpty()) {
            return false;
        }
        String trimmed = json.trim();
        // Success: Rust returns the cancelled Task JSON object ("{...").
        if (trimmed.startsWith("{")) {
            return true;
        }
        return handleCancelError(trimmed);
    }

    /**
     * 处理 cancel 的错误返回：任务已处于终态视为取消成功，其余错误记录告警并返回失败。
     *
     * @param trimmed 已 trim 的 rust 返回文本
     * @return 任务已取消或已终态返回 true，其余错误返回 false
     */
    private boolean handleCancelError(String trimmed) {
        // Error: Rust returns a JSON-quoted string (jni_error_string). A task that
        // is already terminal surfaces as "Task cannot be canceled" / similar from
        // the server -> treat as already-canceled (true), matching the prior SDK
        // isTaskAlreadyTerminal behavior; other errors are real failures (false).
        String msg = readQuotedMessage(trimmed);
        if (msg == null) {
            log.warn("JniA2aClient.cancelTask unexpected result (endpoint={}): {}", endpoint, trimmed);
            return false;
        }
        if (isTerminalCancelMessage(msg)) {
            return true;
        }
        log.warn("JniA2aClient.cancelTask failed (endpoint={}): {}", endpoint, msg);
        return false;
    }

    /**
     * 解析 rust 返回的 JSON 字符串错误文本。
     *
     * @param text 已 trim 的返回文本
     * @return 错误文本；无法解析为 JSON 字符串时返回 null
     */
    private static String readQuotedMessage(String text) {
        try {
            Object parsed = MAPPER.readValue(text, Object.class);
            return parsed instanceof String msg ? msg : null;
        } catch (JsonProcessingException ignored) {
            return null;
        }
    }

    /**
     * 判断错误文本是否表示任务已取消或已处于终态。
     *
     * @param msg 错误文本
     * @return 属于终态语义返回 true
     */
    private static boolean isTerminalCancelMessage(String msg) {
        return msg.contains("cannot be canceled") || msg.contains("cannot be cancelled")
                || msg.contains("TaskNotCancelable");
    }

    /**
     * Fetch an A2A agent card from the Well-Known URI
     * ({@code /.well-known/agent-card.json}) via the Rust {@code reqwest}-backed
     * sink. Returns the raw card JSON body, or {@code null} on error (the
     * caller logs + throws).
     *
     * <p>Only available from L2 / Full: core folds the discovery re-export into
     * {@code a2a_remote}, which standard L1 does not enable.
     *
     * @param baseUrl         the agent's base URL (e.g. {@code http://host:8083})
     * @param path            the card path, or {@code null}/empty for the
     *                        default {@code /.well-known/agent-card.json}
     * @param authHeadersJson a JSON object of header→value, or {@code null}
     * @param timeoutSecs     fetch timeout in seconds (0 = default 30s)
     * @return the raw card JSON body, or {@code null} on failure
     */
    // ANDROID_PROFILE_BEGIN:l2
    public static String fetchWellKnownAgentCard(
            String baseUrl, String path, String authHeadersJson, long timeoutSecs) {
        return nativeFetchAgentCard(baseUrl, path, authHeadersJson, timeoutSecs);
    }
    // ANDROID_PROFILE_END

    /**
     * Resolve the service base URL (scheme + host + port, JSON-RPC path
     * stripped) from the resolved JSON-RPC endpoint in the card. Sinks
     * {@code A2aClientSpecMapper.resolveServiceBaseUrl}.
     *
     * @param cardJson the agent card as a JSON object string
     * @return the base URL, or {@code null} if the card has no resolvable url
     */
    public static String resolveServiceBaseUrl(String cardJson) {
        return nativeResolveServiceBaseUrl(cardJson);
    }

    /**
     * Normalize a raw JSON-RPC endpoint URL. Sinks the rust
     * {@code normalize_json_rpc_url}. Always returns a non-null string.
     */
    public static String normalizeJsonRpcUrl(String url) {
        String out = nativeNormalizeJsonRpcUrl(url == null ? "" : url);
        return out == null ? url : out;
    }

    /**
     * Convert a parsed agent card into the openjiuwen wire-map form. Sinks
     * {@code A2aClientSpecMapper.fromAgentCard}.
     *
     * @param cardJson the agent card as a JSON object string (SDK serialize form)
     * @return the wire-map card as a JSON object string, or {@code null} on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> fromAgentCard(String cardJson) {
        String json;
         {
            json = nativeFromAgentCard(cardJson);
        } 
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (JsonProcessingException e) {
            log.error("JniA2aClient.fromAgentCard parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

    /**
     * Convert a native openjiuwen AgentCard (camelCase {@code inputParams} /
     * {@code outputParams}) into the A2A agent card map the wire client
     * consumes. Sinks the Java-gold {@code A2AAgentCardAdapter.toA2aAgentCard}
     * path — rust
     * {@code openjiuwen_agent_card_to_a2a} is the single conversion point.
     *
     * @param cardJson the openjiuwen AgentCard as a JSON object string
     * @param endpoint the JSON-RPC endpoint URL for the advertised interface
     * @return the A2A agent card as a JSON object string, or {@code null} on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> toA2aAgentCardMap(String cardJson, String endpoint) {
        String json;
         {
            json = nativeToA2aAgentCardMap(cardJson, endpoint);
        } 
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (JsonProcessingException e) {
            log.error("JniA2aClient.toA2aAgentCardMap parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

    /**
     * Append the {@code /a2a/jsonrpc} path to a base URL if missing. Sinks the
     * rust {@code append_json_rpc_path}.
     */
    public static String appendJsonRpcPath(String baseUrl) {
        String out = nativeAppendJsonRpcPath(baseUrl == null ? "" : baseUrl);
        return out == null ? baseUrl : out;
    }

    // 旧内部入口仅在 Full/L2 保留；L1 客户端源码不暴露服务端卡片构建。
    // ANDROID_PROFILE_BEGIN:l2
    /**
     * 将卡片构建转发到服务端桥接，兼容已有桌面调用方。
     * @param inputs 卡片字段
     * @return 构建后的卡片字段
     */
    public static Map<String, Object> buildJsonRpcCard(Map<String, Object> inputs) {
        return JniA2aServer.buildJsonRpcCard(inputs);
    }
    // ANDROID_PROFILE_END

    /**
     * Merge raw A2A wire events into the host result map via the Rust merger
     * (sinks the Java-gold {@code A2aEventResultMerger.merge}). The full
     * pipeline — route hints (IR → COMPLETE → failed → cancelled →
     * in-progress), event walk, typed {@code MergedA2aResult.toMap()} — runs
     * in Rust; Java only serializes the event list to JSON and rehydrates the
     * merged map.
     *
     * @param events wire-event maps ({@code task} / {@code status_update} /
     *               {@code artifact_update} envelopes)
     * @return the merged host result map (empty map for null/empty input)
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> mergeRawEvents(java.util.List<Map<String, Object>> events) {
        if (events == null || events.isEmpty()) {
            return new LinkedHashMap<>();
        }
        Map<String, Object> merged = mergeViaNative(events);
        return merged != null ? merged : new LinkedHashMap<>();
    }

    /**
     * 调用 rust 侧合并事件，并解析返回结果。
     *
     * <p>序列化失败、返回为空或解析失败时统一返回 null，由调用方决定兜底值。
     *
     * @param events wire-event 映射列表
     * @return 合并结果；失败时返回 null
     */
    private static Map<String, Object> mergeViaNative(java.util.List<Map<String, Object>> events) {
        String json;
        try {
            json = nativeMergeRawEvents(MAPPER.writeValueAsString(events));
        } catch (JsonProcessingException t) {
            log.error("JniA2aClient.mergeRawEvents native error: {}", t.toString(), t);
            return null;
        }
        if (json == null || json.isEmpty()) {
            return null;
        }
        return parseMergedMap(json);
    }

    /**
     * 解析 rust 返回的合并结果 JSON。
     *
     * @param json rust 返回的 JSON 文本
     * @return 解析出的结果 Map；解析失败或结果不是对象时返回 null
     */
    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseMergedMap(String json) {
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (JsonProcessingException e) {
            log.error("JniA2aClient.mergeRawEvents parse failed: {}", e.toString());
        }
        return null;
    }

    /** The configured endpoint URL. */
    public String getEndpoint() {
        return endpoint;
    }

    /** Drop the Rust handle — closes the connection pool. Idempotent. */
    public void destroy() {
        if (handle != 0) {
            nativeDestroy(handle);
            log.debug("destroyed: endpoint='{}' handle={}", endpoint, handle);
        }
    }
}
