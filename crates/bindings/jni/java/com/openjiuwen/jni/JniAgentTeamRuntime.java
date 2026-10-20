package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

/**
 * JNI bridge for the Rust async team runtime.
 *
 * <p>All lifecycle behaviour (per-session ledger, state machine, cancellation,
 * late results, merged broadcast) lives in Rust
 * ({@code openjiuwen_core::multi_agent::execution}). Java is a thin JSON
 * marshalling shell: every method takes/returns the JSON contract documented in
 * {@code openspec/changes/add-multi-agent-async-team/p0-interface-draft.md}.
 *
 * <p>Native methods never invoke listeners synchronously. Team events arrive
 * through {@link #dispatchEvent(String)}, which enqueues them on a single-thread
 * daemon executor before calling the current
 * {@link JniAgentTeamListener}. A slow listener therefore cannot block a JNI
 * caller or a Rust worker thread.
 *
 * <p>{@code nativeStart} stamps its {@code sessionId} into
 * {@code message.conversation_id} so the ledger and the team session agree —
 * that is what lets supervisor/worker executor callbacks correlate with the
 * turn.
 */
public final class JniAgentTeamRuntime {

    static {
        NativeLibLoader.load();
    }

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final java.util.concurrent.ExecutorService DISPATCH =
            java.util.concurrent.Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "agent-team-events");
                thread.setDaemon(true);
                return thread;
            });

    private static volatile JniAgentTeamListener listener;

    private JniAgentTeamRuntime() {
    }

    /**
     * Register a team turn and return immediately.
     *
     * @param teamHandle handle from {@link JniMultiAgent#nativeCreate(String)}
     * @param sessionId ledger session; stamped into the message conversation id
     * @param messageJson team message JSON (must be an object)
     * @return {@code {"ok":true,"taskId":"team_1","status":"ACCEPTED"}} or an
     *         {@code {"ok":false,"error":{...}}} envelope
     */
    public static native String nativeStart(long teamHandle, String sessionId,
                                            String messageJson);

    /** First cancel wins; {@code false} when the turn is already terminal. */
    public static native boolean nativeCancel(String taskId);

    public static native String nativeStatus(String taskId);

    /** JSON {@code {"ok":true,"tasks":[...]}} of non-terminal turns. */
    public static native String nativeListOpen(String sessionId);

    public static native void nativeReleaseSession(String sessionId);

    /**
     * Converge deadlines/TTL at {@code nowMs}. Call periodically (e.g. once a
     * second) so deadlines are enforced even if a team run is blocked.
     *
     * @return number of task records transitioned or removed
     */
    public static native int nativeSweep(long nowMs);

    private static native void nativeSetListenerEnabled(boolean enabled);

    /** Install (or clear, with {@code null}) the event listener. */
    public static void setListener(JniAgentTeamListener newListener) {
        listener = newListener;
        nativeSetListenerEnabled(newListener != null);
    }

    public static JniAgentTeamListener getListener() {
        return listener;
    }

    /**
     * Called by the native side for every team event. Enqueues the JSON on the
     * dispatch executor and returns immediately.
     */
    public static void dispatchEvent(String eventJson) {
        DISPATCH.execute(() -> {
            JniAgentTeamListener current = listener;
            if (current == null) {
                return;
            }
            try {
                current.onEvent(eventJson);
            } catch (Throwable t) {
                // A broken listener must not poison the dispatch thread or the
                // Rust producer; surface it on stderr and keep going.
                System.err.println("[JniAgentTeamRuntime] listener failed: " + t);
            }
        });
    }

    // ------------------------------------------------------------------
    // Convenience wrappers returning raw JSON nodes.
    // ------------------------------------------------------------------

    /** Parse a native response; throws on malformed JSON. */
    public static JsonNode parse(String json) {
        try {
            JsonNode root = MAPPER.readTree(json);
            if (root == null) {
                throw new IllegalStateException("empty agent-team response");
            }
            return root;
        } catch (Exception error) {
            throw new IllegalStateException("invalid agent-team response: " + json, error);
        }
    }
}
