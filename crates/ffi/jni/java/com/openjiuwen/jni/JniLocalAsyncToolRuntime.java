package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import com.fasterxml.jackson.core.JsonProcessingException;
/**
 * JNI bridge for the Rust local-async-tool runtime.
 *
 * <p>All lifecycle behaviour (task ledger, first-terminal-wins, late results,
 * cancellation, merge windows) lives in Rust
 * ({@code openjiuwen_core::duplexagent::local_async}). Java is a thin JSON
 * marshalling shell: every method takes/returns the JSON contract described
 * below.
 *
 * <p>Native methods never invoke listeners synchronously. Task events arrive
 * through {@link #dispatchEvent(String)}, which enqueues them on a single-thread
 * daemon executor before calling the current
 * {@link JniLocalAsyncToolListener}. A slow listener therefore cannot block a
 * JNI caller or a Rust worker thread.
 *
 * <p>Register a listener with {@link #setListener(JniLocalAsyncToolListener)}.
 * Passing {@code null} disables native event publication.
 */
public final class JniLocalAsyncToolRuntime {
    private static final Logger LOG = LoggerFactory.getLogger(JniLocalAsyncToolRuntime.class);
    static {
        NativeLibLoader.load();
    }

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final java.util.concurrent.ExecutorService DISPATCH =
            java.util.concurrent.Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = java.util.concurrent.Executors.defaultThreadFactory().newThread(runnable);
                thread.setDaemon(true);
                thread.setUncaughtExceptionHandler((failedThread, failure) ->
                        com.openjiuwen.core.common.logging.Loggers.AGENT.error(
                                "uncaught exception in " + failedThread.getName() + ": " + failure));
                return thread;
            });

    private static volatile JniLocalAsyncToolListener listener;

    private JniLocalAsyncToolRuntime() {
    }

    /**
     * Register a task in the ledger.
     *
     * @param requestJson start request JSON (sessionId/callId/toolName required)
     * @return {@code {"ok":true,"taskId":"lat_...","status":"STARTED"}} or an
     *         {@code {"ok":false,"error":{...}}} envelope
     */
    public static native String nativeStart(String requestJson);

    public static native String nativeMarkRunning(String taskId);

    public static native String nativeComplete(String completionJson);

    public static native String nativeFail(String failureJson);

    public static native void nativeProgress(String progressJson);

    /** First cancel wins; returns {@code false} when the task is already terminal. */
    public static native boolean nativeCancel(String taskId);

    public static native boolean nativeIsCancelled(String taskId);

    /** Cancel every open task in the session; returns the number transitioned. */
    public static native int nativeCancelBySession(String sessionId);

    /** Cancel the task registered under {@code (sessionId, callId)}. */
    public static native boolean nativeCancelByCallId(String sessionId, String callId);

    /** Cancel every open task in a merge group; returns the number transitioned. */
    public static native int nativeCancelByGroup(String sessionId, String groupId);

    /** JSON array of non-terminal tasks in creation order. */
    public static native String nativeListOpen(String sessionId);

    public static native String nativeStatus(String taskId);

    public static native void nativeReleaseSession(String sessionId);

    /**
     * Converge deadlines/TTL at {@code nowMs}. Call periodically (e.g. once a
     * second) so {@code deadlineMs} is enforced even if a worker is blocked.
     *
     * @return number of task records transitioned or removed
     */
    public static native int nativeSweep(long nowMs);

    private static native void nativeSetListenerEnabled(boolean enabled);

    /** Install (or clear, with {@code null}) the event listener. */
    public static void setListener(JniLocalAsyncToolListener newListener) {
        listener = newListener;
        nativeSetListenerEnabled(newListener != null);
    }

    public static JniLocalAsyncToolListener getListener() {
        return listener;
    }

    /**
     * Called by the native side for every task event. Enqueues the JSON on the
     * dispatch executor and returns immediately.
     */
    public static void dispatchEvent(String eventJson) {
        DISPATCH.execute(() -> {
            JniLocalAsyncToolListener current = listener;
            if (current == null) {
                return;
            }
             {
                current.onEvent(eventJson);
            } 
        });
    }

    // ------------------------------------------------------------------
    // Convenience wrappers returning typed handles/statuses.
    // ------------------------------------------------------------------

    /**
     * Start a task and parse the response into a typed handle.
     *
     * @throws IllegalStateException when the native call returns {@code ok=false}
     */
    public static LocalAsyncToolHandle start(String requestJson) {
        return LocalAsyncToolHandle.fromJson(nativeStart(requestJson));
    }

    /** Query a task status; {@code null} when unknown/expired. */
    public static LocalAsyncToolStatus status(String taskId) {
        try {
            JsonNode root = MAPPER.readTree(nativeStatus(taskId));
            if (root == null || !root.path("ok").asBoolean(false)) {
                throw new IllegalStateException("status() returned no value");
            }
            return LocalAsyncToolStatus.fromWire(root.path("status").asText(null));
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("status() returned no value");
        }
    }
}
