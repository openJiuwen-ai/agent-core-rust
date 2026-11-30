package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import com.fasterxml.jackson.core.JsonProcessingException;
/**
 * JNI bridge for the Rust duplex turn runtime (P5).
 *
 * <p>Turn lifecycle/state lives in
 * {@code openjiuwen_core::runner::duplex_turns::DuplexTurnRegistry}. This class
 * only marshals JSON and dispatches {@code TURN_*} events to the installed
 * {@link JniDuplexTurnListener}. Native methods never call Java synchronously:
 * {@link #dispatchEvent(String)} enqueues on a single-thread daemon executor.
 *
 * <p>Unlike {@link JniAgentTeamRuntime} (one in-flight turn per session,
 * {@code TEAM_BUSY}), the duplex runtime keeps one <b>foreground</b> turn per
 * session and admits background completion rounds (`U*`) outside that slot.
 * A new foreground turn supersedes the current one.
 */
public final class JniDuplexTurnRuntime {
    private static final Logger LOG = LoggerFactory.getLogger(JniDuplexTurnRuntime.class);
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

    private static volatile JniDuplexTurnListener listener;

    private JniDuplexTurnRuntime() {
    }

    /**
     * Admit one turn and return immediately.
     *
     * @param teamHandle handle from {@link JniMultiAgent#nativeCreate(String)}
     * @param sessionId  conversation/session id shared by the dialogue's turns
     * @param messageJson team message JSON (must be an object)
     * @return {@code {"ok":true,"turnId":"turn_1",...}} or an error envelope
     */
    public static native String nativeStartTurn(long teamHandle, String sessionId,
                                                String messageJson);

    /** Append an input to a live turn (steer / same-turn input). */
    public static native String nativeSendInput(String turnId, String messageJson);

    /** First cancel wins; {@code false} when the turn is already terminal. */
    public static native boolean nativeCancelTurn(String turnId);

    public static native String nativeTurnStatus(String turnId);

    /** JSON {@code {"ok":true,"turns":[...]}} for one session. */
    public static native String nativeListTurns(String sessionId);

    /**
     * Converge terminal/TTL records against the registry clock. Call
     * periodically so completed turns do not accumulate.
     *
     * @return number of removed records
     */
    public static native int nativeTurnSweep();

    /**
     * Prepare a live single duplex agent for the turn runtime: registers the
     * late-result merge rail. Call once before the first
     * {@link #nativeStartAgentTurn} for the agent.
     *
     * @param agentId id of a live {@code com.openjiuwen.core.duplexagent.DuplexReActAgent}
     * @return {@code {"ok":true}} or an error envelope
     */
    public static native String nativePrepareAgentTurn(String agentId);

    /**
     * Admit one foreground turn on a **single** duplex agent.
     *
     * <p>All turns of one conversation share the agent's base session. A newer
     * turn supersedes the current one; a late DA/tool result is merged into the
     * successor's next model call (one merged answer).
     *
     * @param agentId     id of a live {@code DuplexReActAgent}
     * @param sessionId   conversation/session id shared by the dialogue's turns
     * @param messageJson user message JSON (must be an object with {@code query})
     * @param turnId      optional caller-selected turn id; also used as the
     *                    local-async merge group id. Blank lets the registry
     *                    generate {@code turn_N}.
     * @return {@code {"ok":true,"turnId":"turn_1",...}} or an error envelope
     */
    public static native String nativeStartAgentTurn(String agentId, String sessionId,
                                                     String messageJson, String turnId);

    private static native void nativeSetListenerEnabled(boolean enabled);

    /** Install (or clear, with {@code null}) the event listener. */
    public static void setListener(JniDuplexTurnListener newListener) {
        listener = newListener;
        nativeSetListenerEnabled(newListener != null);
    }

    public static JniDuplexTurnListener getListener() {
        return listener;
    }

    /** Called by native code for every {@code TURN_*} event. */
    public static void dispatchEvent(String eventJson) {
        DISPATCH.execute(() -> {
            JniDuplexTurnListener current = listener;
            if (current == null) {
                return;
            }
             {
                current.onEvent(eventJson);
            } 
        });
    }

    /** Parse a native response; throws on malformed JSON. */
    public static JsonNode parse(String json) {
        try {
            JsonNode root = MAPPER.readTree(json);
            if (root == null) {
                throw new IllegalStateException("empty duplex-turn response");
            }
            return root;
        } catch (JsonProcessingException error) {
            throw new IllegalStateException("invalid duplex-turn response: " + json, error);
        }
    }
}
