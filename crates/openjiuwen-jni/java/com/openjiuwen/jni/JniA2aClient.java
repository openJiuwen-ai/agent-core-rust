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
