package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.LinkedHashMap;
import java.util.Map;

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
        } catch (Exception e) {
            throw new IllegalArgumentException("Failed to serialize A2aClientConfig", e);
        }
        this.handle = nativeCreate(cfgJson);
        if (this.handle == 0) {
            throw new RuntimeException("JniA2aClient.nativeCreate returned 0 (config parse failed in Rust) for endpoint: "
                    + endpoint);
        }
        log.debug("JniA2aClient created: endpoint='{}' handle={}", endpoint, handle);
    }

    // --- native methods (registered by Rust JNI_OnLoad) ---

    private native long nativeCreate(String configJson);
    private native String nativeCancelTask(long handle, String taskId, float timeout);
    private native void nativeDestroy(long handle);
    // Chunk G: well-known agent-card discovery (Rust owns the HTTP fetch via
    // reqwest; Java rehydrates the body into the SDK AgentCard via JsonUtil).
    private static native String nativeFetchAgentCard(
            String baseUrl, String path, String authHeadersJson, long timeoutSecs);
    // Chunk H: card/URL wire-map conversions (Rust owns the logic; Java thin
    // shell serializes inputs to JSON and rehydrates the result map back).
    private static native String nativeResolveServiceBaseUrl(String cardJson);
    private static native String nativeNormalizeJsonRpcUrl(String url);
    private static native String nativeFromAgentCard(String cardJson);
    private static native String nativeToA2aAgentCardMap(String cardJson, String endpoint);
    private static native String nativeAppendJsonRpcPath(String baseUrl);
    private static native String nativeBuildJsonRpcCard(String inputsJson);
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
        try {
            json = nativeCancelTask(handle, taskId, timeout);
        } catch (Throwable t) {
            log.error("JniA2aClient.cancelTask native error (endpoint={}): {}", endpoint, t.toString(), t);
            return false;
        }
        if (json == null || json.isEmpty()) {
            return false;
        }
        String trimmed = json.trim();
        // Success: Rust returns the cancelled Task JSON object ("{...").
        if (trimmed.startsWith("{")) {
            return true;
        }
        // Error: Rust returns a JSON-quoted string (jni_error_string). A task that
        // is already terminal surfaces as "Task cannot be canceled" / similar from
        // the server -> treat as already-canceled (true), matching the prior SDK
        // isTaskAlreadyTerminal behavior; other errors are real failures (false).
        try {
            Object parsed = MAPPER.readValue(trimmed, Object.class);
            if (parsed instanceof String msg) {
                if (msg.contains("cannot be canceled") || msg.contains("cannot be cancelled")
                        || msg.contains("TaskNotCancelable")) {
                    return true;
                }
                log.warn("JniA2aClient.cancelTask failed (endpoint={}): {}", endpoint, msg);
                return false;
            }
        } catch (Exception ignored) {
            // fall through
        }
        log.warn("JniA2aClient.cancelTask unexpected result (endpoint={}): {}", endpoint, trimmed);
        return false;
    }

    /**
     * Fetch an A2A agent card from the Well-Known URI
     * ({@code /.well-known/agent-card.json}) via the Rust {@code reqwest}-backed
     * sink. Returns the raw card JSON body, or {@code null} on error (the
     * caller logs + throws).
     *
     * @param baseUrl         the agent's base URL (e.g. {@code http://host:8083})
     * @param path            the card path, or {@code null}/empty for the
     *                        default {@code /.well-known/agent-card.json}
     * @param authHeadersJson a JSON object of header→value, or {@code null}
     * @param timeoutSecs     fetch timeout in seconds (0 = default 30s)
     * @return the raw card JSON body, or {@code null} on failure
     */
    public static String fetchWellKnownAgentCard(
            String baseUrl, String path, String authHeadersJson, long timeoutSecs) {
        try {
            return nativeFetchAgentCard(baseUrl, path, authHeadersJson, timeoutSecs);
        } catch (Throwable t) {
            log.error("JniA2aClient.fetchWellKnownAgentCard native error (baseUrl={}): {}",
                    baseUrl, t.toString(), t);
            return null;
        }
    }

    /**
     * Resolve the service base URL (scheme + host + port, JSON-RPC path
     * stripped) from the resolved JSON-RPC endpoint in the card. Sinks
     * {@code A2aClientSpecMapper.resolveServiceBaseUrl}.
     *
     * @param cardJson the agent card as a JSON object string
     * @return the base URL, or {@code null} if the card has no resolvable url
     */
    public static String resolveServiceBaseUrl(String cardJson) {
        try {
            return nativeResolveServiceBaseUrl(cardJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.resolveServiceBaseUrl native error: {}", t.toString(), t);
            return null;
        }
    }

    /**
     * Normalize a raw JSON-RPC endpoint URL. Sinks the rust
     * {@code normalize_json_rpc_url}. Always returns a non-null string.
     */
    public static String normalizeJsonRpcUrl(String url) {
        try {
            String out = nativeNormalizeJsonRpcUrl(url == null ? "" : url);
            return out == null ? url : out;
        } catch (Throwable t) {
            log.error("JniA2aClient.normalizeJsonRpcUrl native error: {}", t.toString(), t);
            return url;
        }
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
        try {
            json = nativeFromAgentCard(cardJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.fromAgentCard native error: {}", t.toString(), t);
            return new LinkedHashMap<>();
        }
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (Exception e) {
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
        try {
            json = nativeToA2aAgentCardMap(cardJson, endpoint);
        } catch (Throwable t) {
            log.error("JniA2aClient.toA2aAgentCardMap native error: {}", t.toString(), t);
            return new LinkedHashMap<>();
        }
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (Exception e) {
            log.error("JniA2aClient.toA2aAgentCardMap parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

    /**
     * Append the {@code /a2a/jsonrpc} path to a base URL if missing. Sinks the
     * rust {@code append_json_rpc_path}.
     */
    public static String appendJsonRpcPath(String baseUrl) {
        try {
            String out = nativeAppendJsonRpcPath(baseUrl == null ? "" : baseUrl);
            return out == null ? baseUrl : out;
        } catch (Throwable t) {
            log.error("JniA2aClient.appendJsonRpcPath native error: {}", t.toString(), t);
            return baseUrl;
        }
    }

    /**
     * Build the SDK JSON-RPC {@code AgentCard} wire map from the 8-key input
     * map ({@code name/description/version/jsonRpcUrl/inputModes/outputModes/
     * skills/capabilities}). Sinks rust
     * {@code sdk_agent_card_factory::build_json_rpc_card_from_json} — JNI only
     * passes data through; the returned map rehydrates into the SDK
     * {@code AgentCard} (see {@code A2aAgentCardBuilder}).
     *
     * @param inputs the 8-key card input map
     * @return the full card wire map, or an empty map on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> buildJsonRpcCard(Map<String, Object> inputs) {
        String inputsJson;
        try {
            inputsJson = MAPPER.writeValueAsString(inputs == null ? Map.of() : inputs);
        } catch (Exception e) {
            log.error("JniA2aClient.buildJsonRpcCard: serialize inputs failed: {}", e.toString());
            return new LinkedHashMap<>();
        }
        String json;
        try {
            json = nativeBuildJsonRpcCard(inputsJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.buildJsonRpcCard native error: {}", t.toString(), t);
            return new LinkedHashMap<>();
        }
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (Exception e) {
            log.error("JniA2aClient.buildJsonRpcCard parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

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
        String json;
        try {
            json = nativeMergeRawEvents(MAPPER.writeValueAsString(events));
        } catch (Throwable t) {
            log.error("JniA2aClient.mergeRawEvents native error: {}", t.toString(), t);
            return new LinkedHashMap<>();
        }
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (Exception e) {
            log.error("JniA2aClient.mergeRawEvents parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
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
