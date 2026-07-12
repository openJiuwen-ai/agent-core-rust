package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Map;

/**
 * JNI bridge for Rust {@code AgentSessionApi} (the agent session surface).
 *
 * <p>The actual session behavior (state get/update/dump, stream write, pre/post-run
 * CAS-idempotent hooks, resetRunState, workflow session creation, interaction)
 * lives in Rust at {@code session/agent_session.rs}. The Java side is a thin
 * delegation shell: it serializes inputs to JSON, calls the native method with a
 * registry handle, and deserializes the result. No behavioral logic lives in Java
 * (core rule: Rust implements behavior, Java is a thin delegation glue layer).
 *
 * <p>Registry-id model: {@link #nativeCreate(String)} returns a process-unique String
 * id (the Rust side keeps an {@code Arc<AgentSessionApi>} in a global registry).
 * All subsequent calls take that id. {@link #nativeDispose(String)} drops the entry.
 *
 * <p>Only the production-exercised subset is bridged: ctor (sessionId + envs + card +
 * streamModes), {@code getSessionId}, {@code getState}, {@code updateState},
 * {@code writeStream}, {@code getInner}, {@code resetRunState},
 * {@code streamIterator}, {@code preRun}. Unused methods ({@code postRun},
 * {@code interact}, {@code writeCustomStream}, {@code writeTraceStream},
 * {@code streamOutput}, {@code createWorkflowSession}, {@code getEnv*},
 * {@code getAgent*}, {@code dumpState}) are not bridged in the current migration
 * scope — the Cockpit subclass ({@code CockpitAgentSessionApi}) overrides several
 * and is the production entry; base calls are not made from app code.
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}. Until wired
 * (step 3c Rust follow-up), calls raise {@link UnsatisfiedLinkError}.
 */
public final class JniAgentSessionApi {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    static {
        NativeLibLoader.load();
    }

    private JniAgentSessionApi() {
    }

    public static native String nativeCreate(String sessionId, String envsJson,
                                            String cardJson, String streamModesJson);

    public static native void nativeDispose(String handle);

    public static native String nativeGetSessionId(String handle);

    public static native String nativeGetState(String handle, String key);

    public static native void nativeUpdateState(String handle, String stateJson);

    public static native void nativeWriteStream(String handle, String dataJson);

    public static native String nativeGetInner(String handle);

    public static native void nativeResetRunState(String handle);

    public static native String nativeStreamIterator(String handle);

    public static native void nativePreRun(String handle, String inputsJson);

    // --- Java-friendly wrappers ---

    public static String create(String sessionId, Map<String, Object> envs,
                               Object card, Object streamModes) {
        try {
            String envsJson = envs != null ? MAPPER.writeValueAsString(envs) : "null";
            String cardJson = card != null ? MAPPER.writeValueAsString(card) : "null";
            String modesJson = streamModes != null ? MAPPER.writeValueAsString(streamModes) : "null";
            return nativeCreate(sessionId != null ? sessionId : "null",
                    envsJson, cardJson, modesJson);
        } catch (Exception e) {
            throw new RuntimeException("JniAgentSessionApi.create serialize failed: " + e.getMessage(), e);
        }
    }

    public static void updateState(String handle, Map<String, Object> state) {
        try {
            nativeUpdateState(handle, MAPPER.writeValueAsString(state));
        } catch (Exception e) {
            throw new RuntimeException("JniAgentSessionApi.updateState serialize failed: " + e.getMessage(), e);
        }
    }

    public static void writeStream(String handle, Object data) {
        try {
            nativeWriteStream(handle, MAPPER.writeValueAsString(data));
        } catch (Exception e) {
            throw new RuntimeException("JniAgentSessionApi.writeStream serialize failed: " + e.getMessage(), e);
        }
    }

    public static void preRun(String handle, Object inputs) {
        try {
            nativePreRun(handle, inputs != null ? MAPPER.writeValueAsString(inputs) : "null");
        } catch (Exception e) {
            throw new RuntimeException("JniAgentSessionApi.preRun serialize failed: " + e.getMessage(), e);
        }
    }
}
