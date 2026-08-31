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
 * <p>Used by jiuwen_sa_java on the <b>rust</b> core backend in place of the
 * pure-Java {@code A2ARemoteClient} (which wraps the a2a-java-sdk). The Rust
 * client speaks the A2A v1 spec method names ({@code message/send} /
 * {@code message/stream}); the nav/pc servers accept these via their
 * {@code enable_v0_3_compat=True} flag, so wire interop is transparent.
 *
 * <p>API parity with {@code A2ARemoteClient.invokeStreaming(inputs, null)}:
 * the caller passes {@code {query, conversation_id}} and reads
 * {@code result.get("output")} (the merged final text, with {@code *_chunk}
 * intermediate artifacts filtered out by Rust).
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeCreate(configJson)} — {@code {"endpoint":"...","streaming":true}}</li>
 *   <li>{@code nativeSendMessage} → {@code {"output":"<text>"}} (or JSON string error)</li>
 *   <li>{@code nativeGetTask} → JSON Task object</li>
 * </ul>
 *
 * <p>Lifecycle: {@link #destroy()} (or JVM shutdown hook) drops the Rust
 * handle so the reqwest connection pool is closed.
 */
public class JniA2aClient {

    private static final Logger log = LoggerFactory.getLogger(JniA2aClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** Default send timeout in seconds (mirrors A2ASSECallTool 180s / Rust DEFAULT_TIMEOUT). */
    public static final float DEFAULT_TIMEOUT = 180.0f;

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
    private native String nativeSendMessage(long handle, String requestJson, float timeout);
    private native String nativeGetTask(long handle, String taskId, float timeout);
    private native String nativeCancelTask(long handle, String taskId, float timeout);
    private native void nativeDestroy(long handle);
    // Streaming (pull-mode poll loop, task 1.4; Rust side spike 2 in jni_a2a.rs).
    // nativePollEvent returns each event already normalized to the wire-map form
    // ({"task"|"message"|"status_update"|"artifact_update"}) by Rust
    // transformer::client_event_to_map (task 1.5), so callers do NOT need
    // A2aClientSpecMapper.clientEventToMap on a SDK ClientEvent.
    private native long nativeSendStreamingStart(long handle, String requestJson, float timeout);
    private native String nativePollEvent(long streamHandle, long timeoutMs);
    private native void nativeSendStreamingStop(long streamHandle);
    // Chunk G: well-known agent-card discovery (Rust owns the HTTP fetch via
    // reqwest; Java rehydrates the body into the SDK AgentCard via JsonUtil).
    private static native String nativeFetchAgentCard(
            String baseUrl, String path, String authHeadersJson, long timeoutSecs);
    // Chunk H: raw wire-map event merge + response transform (Rust owns the
    // merger/transformer logic; Java thin shell serializes the wire maps to
    // JSON and rehydrates the result map back).
    private static native String nativeMergeEvents(String eventsJson);
    private static native String nativeFromA2aResponse(String responseJson);
    private static native String nativeResolveServiceBaseUrl(String cardJson);
    private static native String nativeNormalizeJsonRpcUrl(String url);
    private static native String nativeFromAgentCard(String cardJson);
    private static native String nativeToA2aAgentCardMap(String cardJson, String endpoint);
    private static native String nativeBuildSendMessageRequest(String inputsJson);
    private static native String nativeFromA2aMessage(String messageJson);
    private static native String nativeExtractTextFromParts(String valueJson);
    private static native String nativeAppendJsonRpcPath(String baseUrl);

    // --- A2A client API ---

    /**
     * Send a message and return the merged final text (runs the SSE stream to
     * completion, filters {@code *_chunk} artifacts). Matches
     * {@code A2ARemoteClient.invokeStreaming(inputs, null)}'s output field.
     *
     * @param inputs  {@code {"query":"...","conversation_id":"..."}}
     * @param timeout seconds (≤0 = no timeout; use {@link #DEFAULT_TIMEOUT})
     * @return a map with an {@code "output"} String key (the final text), or
     *         an {@code "error"} key on failure — the same shape
     *         {@code A2aEventResultMerger.merge} produces and
     *         {@code A2ACallTool} reads.
     */
    @SuppressWarnings("unchecked")
    public Map<String, Object> sendMessage(Map<String, Object> inputs, float timeout) {
        String reqJson;
        try {
            reqJson = MAPPER.writeValueAsString(inputs);
        } catch (Exception e) {
            log.error("JniA2aClient.sendMessage: serialize inputs failed: {}", e.toString());
            return Map.of("error", "serialize inputs failed: " + e.getMessage());
        }
        String json;
        try {
            json = nativeSendMessage(handle, reqJson, timeout);
        } catch (Throwable t) {
            log.error("JniA2aClient.sendMessage native error (endpoint={}): {}", endpoint, t.toString(), t);
            return Map.of("error", "native call failed: " + t.getMessage());
        }
        if (json == null || json.isEmpty()) {
            return Map.of("output", "");
        }
        String trimmed = json.trim();
        try {
            Object parsed = MAPPER.readValue(trimmed, Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
            if (parsed instanceof String s) {
                // Rust returned a JSON string error (jni_error_string convention).
                return Map.of("error", s);
            }
            return Map.of("error", "unexpected result type: " + parsed.getClass());
        } catch (Exception e) {
            return Map.of("error", "parse result failed: " + e.getMessage());
        }
    }

    /** Convenience: send with the default timeout. */
    public Map<String, Object> sendMessage(Map<String, Object> inputs) {
        return sendMessage(inputs, DEFAULT_TIMEOUT);
    }

    /**
     * Cancel a task by id ({@code tasks/cancel}). Returns {@code true} if the
     * task was cancelled or was already terminal (the server returns
     * TaskNotCancelableError, treated as already-canceled); {@code false} on
     * other failures.
     *
     * @param taskId  the A2A task id to cancel
     * @param timeout seconds (≤0 = no timeout; use {@link #DEFAULT_TIMEOUT})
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

    // --- streaming API (pull-mode poll loop; task 1.4) ---
    // Rust side (jni_a2a.rs) drives the A2aEventStream on a tokio task and feeds
    // events through an mpsc channel; Java polls. The poll loop itself (terminal
    // / input-required detection, onEvent dispatch, merge) lives in the caller
    // (A2ARemoteClient.invokeStreaming) -- these are thin low-level wrappers.

    /**
     * Start a streaming send. Returns a stream handle ({@code >0}), or {@code 0}
     * on error. Pair with {@link #pollEvent} / {@link #sendStreamingStop}.
     *
     * @param requestJson {@code {"query":"...","conversation_id":"..."}} (same
     *                    shape as {@link #sendMessage}'s inputs, serialized)
     * @param timeout     seconds (≤0 = no timeout; use {@link #DEFAULT_TIMEOUT})
     */
    public long sendStreamingStart(String requestJson, float timeout) {
        return nativeSendStreamingStart(handle, requestJson, timeout);
    }

    /**
     * Poll the next normalized event map as JSON. Returns {@code null} when the
     * stream ended, the poll timed out, or the handle is unknown.
     *
     * @param streamHandle handle from {@link #sendStreamingStart}
     * @param timeoutMs    max wait for the next event (≤0 = 30s default)
     */
    public String pollEvent(long streamHandle, long timeoutMs) {
        return nativePollEvent(streamHandle, timeoutMs);
    }

    /**
     * Abort the stream driver and drop the receiver. Safe to call after
     * {@link #pollEvent} returned {@code null}.
     */
    public void sendStreamingStop(long streamHandle) {
        nativeSendStreamingStop(streamHandle);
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
     * Merge a batch of raw A2A wire-map events into a single openjiuwen result
     * map. Sinks {@code A2aEventResultMerger.merge(List<Map>)}: each event is a
     * {@code {"task"|"message"|"status_update"|"artifact_update"}} wire map;
     * Rust dispatches (artifact-aware → input-required-only → generic text →
     * fallback) and returns {@code {output, status, result_type, task_id,
     * sessionId, artifacts, metadata}}.
     *
     * @param events the raw event wire-maps (may be empty)
     * @return the merged result map, or an empty map on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> mergeEvents(java.util.List<Map<String, Object>> events) {
        String eventsJson;
        try {
            eventsJson = MAPPER.writeValueAsString(events == null ? java.util.Collections.emptyList() : events);
        } catch (Exception e) {
            log.error("JniA2aClient.mergeEvents: serialize events failed: {}", e.toString());
            return new LinkedHashMap<>();
        }
        String json;
        try {
            json = nativeMergeEvents(eventsJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.mergeEvents native error: {}", t.toString(), t);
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
            log.error("JniA2aClient.mergeEvents parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

    /**
     * Convert a raw A2A response wire-map (task / message / status_update /
     * artifact_update, or a {@code List[0] + fallback} array) into the
     * openjiuwen result format. Sinks {@code A2ATransformer.fromA2aResponse}.
     *
     * @param response the raw response wire-map (Map or List)
     * @return the result map, or an empty map on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> fromA2aResponse(Object response) {
        String responseJson;
        try {
            responseJson = MAPPER.writeValueAsString(response == null ? "" : response);
        } catch (Exception e) {
            log.error("JniA2aClient.fromA2aResponse: serialize response failed: {}", e.toString());
            return new LinkedHashMap<>();
        }
        String json;
        try {
            json = nativeFromA2aResponse(responseJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.fromA2aResponse native error: {}", t.toString(), t);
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
            log.error("JniA2aClient.fromA2aResponse parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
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
     * Normalize a raw JSON-RPC endpoint URL. Sinks
     * {@code A2aUrlUtils.normalizeJsonRpcUrl}. Always returns a non-null string.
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
     * Build the A2A {@code message/send} request wire-map from openjiuwen
     * inputs. Sinks {@code A2ATransformer.toA2aRequest}.
     *
     * @param inputsJson {@code {"query":"...","sessionId":"..."}} (serialized)
     * @return {@code {"message":{message_id, role:"ROLE_USER", context_id?,
     *         task_id?, parts:[{text}], metadata?}}}, or an empty map on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> buildSendMessageRequest(Map<String, Object> inputs) {
        String inputsJson;
        try {
            inputsJson = MAPPER.writeValueAsString(inputs == null ? Map.of() : inputs);
        } catch (Exception e) {
            log.error("JniA2aClient.buildSendMessageRequest: serialize inputs failed: {}", e.toString());
            return new LinkedHashMap<>();
        }
        String json;
        try {
            json = nativeBuildSendMessageRequest(inputsJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.buildSendMessageRequest native error: {}", t.toString(), t);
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
            log.error("JniA2aClient.buildSendMessageRequest parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

    /**
     * Convert an inbound A2A message wire-map to openjiuwen agent inputs. Sinks
     * {@code A2ATransformer.fromA2aMessage}.
     *
     * @param messageJson the A2A message wire-map (serialized)
     * @return {@code {query?, sessionId?, conversation_id?, task_id?,
     *         ...metadata}}, or an empty map on failure
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> fromA2aMessage(Map<String, Object> message) {
        String messageJson;
        try {
            messageJson = MAPPER.writeValueAsString(message == null ? Map.of() : message);
        } catch (Exception e) {
            log.error("JniA2aClient.fromA2aMessage: serialize message failed: {}", e.toString());
            return new LinkedHashMap<>();
        }
        String json;
        try {
            json = nativeFromA2aMessage(messageJson);
        } catch (Throwable t) {
            log.error("JniA2aClient.fromA2aMessage native error: {}", t.toString(), t);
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
            log.error("JniA2aClient.fromA2aMessage parse failed: {}", e.toString());
        }
        return new LinkedHashMap<>();
    }

    /**
     * Extract text from a parts value (bare string → itself; array of
     * {@code {text|TEXT|content}} parts joined by {@code \n}). Sinks
     * {@code A2aMapUtils.extractTextFromParts}. Returns {@code null} when the
     * parts hold no non-blank text.
     */
    public static String extractTextFromParts(Object rawParts) {
        String valueJson;
        try {
            valueJson = MAPPER.writeValueAsString(rawParts == null ? "" : rawParts);
        } catch (Exception e) {
            log.error("JniA2aClient.extractTextFromParts: serialize failed: {}", e.toString());
            return null;
        }
        try {
            String out = nativeExtractTextFromParts(valueJson);
            if (out == null) {
                return null;
            }
            return out.isEmpty() ? null : out;
        } catch (Throwable t) {
            log.error("JniA2aClient.extractTextFromParts native error: {}", t.toString(), t);
            return null;
        }
    }

    /**
     * Does the parts value carry non-blank text? Sinks
     * {@code A2aMapUtils.hasTextParts}.
     */
    public static boolean hasTextParts(Object rawParts) {
        String text = extractTextFromParts(rawParts);
        return text != null && !text.isBlank();
    }

    /**
     * Append the {@code /a2a/jsonrpc} path to a base URL if missing. Sinks
     * {@code A2aUrlUtils.appendJsonRpcPath}.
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
