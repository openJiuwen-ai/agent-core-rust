package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge shell for Rust {@code AgentSessionApi} (the agent session surface).
 *
 * <p><b>Current wiring (verified 2026-08-31):</b> a subset of the native methods
 * declared here <i>are</i> registered in Rust {@code JNI_OnLoad} and form the
 * live Java↔Rust session bridge:
 *
 * <ul>
 *   <li>{@code jni_agent_session.rs} ({@code register_agent_session_methods},
 *       JNI_OnLoad):
 *       {@link #nativeWriteStreamBySessionId},
 *       {@link #nativeGetEnvBySessionId},
 *       {@link #nativeGetStateBySessionId},
 *       {@link #nativeUpdateStateBySessionId},
 *       {@link #nativeMarkSuperseded}</li>
 *   <li>{@code jni_barge_mirror.rs} ({@code register_barge_mirror}, JNI_OnLoad):
 *       {@link #nativeHadPlaceholder},
 *       {@link #nativeIsAbandonedCall},
 *       {@link #nativeIsHostSuperseded}</li>
 * </ul>
 *
 * <p>These reach the live Rust duplex session registered under a
 * {@code sessionId} (scheduler lookup), e.g. mid-flight Java-rail
 * {@code writeStream} frames reach the A2A poll path via
 * {@link ForwardingAgentSessionApi}, and barge/supersede queries hit the Rust
 * process-wide stores ({@code SupersededHostTaskStore} /
 * {@code InFlightDelegationRegistry}).
 *
 * <p><b>Legacy handle-based reserve (NOT registered, raises
 * {@link UnsatisfiedLinkError}):</b> {@link #nativeCreate},
 * {@link #nativeDispose}, {@link #nativeGetSessionId}, {@link #nativeGetState},
 * {@link #nativeUpdateState}, {@link #nativeWriteStream}, {@link #nativeGetInner},
 * {@link #nativeResetRunState}, {@link #nativeStreamIterator}, {@link #nativePreRun}.
 * These were designed for a registry-handle delegation model (serialize inputs to
 * JSON, call native with a handle, deserialize the result) from the pre-stage-2
 * sink plan; production now indexes sessions by {@code sessionId} instead, so only
 * the by-session-id methods above are wired. They are preserved for reference and
 * must not be called.
 *
 * @see com.openjiuwen.core.session.AgentSessionApi
 * @see com.openjiuwen.core.session.TaskScopedAgentSessionApi
 * @see com.openjiuwen.jni.ForwardingAgentSessionApi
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

    /**
     * Write an {@code OutputSchema} JSON frame into the live Rust duplex
     * session registered under {@code sessionId} (scheduler lookup). Used by
     * {@link ForwardingAgentSessionApi} so Java rails mid-flight
     * {@code writeStream} reaches the A2A poll path.
     */
    public static native void nativeWriteStreamBySessionId(String sessionId, String dataJson);

    /**
     * Read an env value from the live Rust duplex session (scheduler lookup).
     * Used by {@link ForwardingAgentSessionApi} so Context Hub rails see
     * {@code deviceId} seeded in {@code stream_via_controller}.
     *
     * @return raw string for string envs, JSON text for other types, or {@code null}
     */
    public static native String nativeGetEnvBySessionId(String sessionId, String key);

    /**
     * Read global state from the live Rust duplex session (e.g. {@code cms.deviceId}).
     */
    public static native String nativeGetStateBySessionId(String sessionId, String key);

    // --- rust-backed thin shells for DuplexDelegationSession (rust core owns the stores) ---

    public static native void nativeUpsertPending(String sessionId, String remoteAgentId,
            String childConversationId, String a2aTaskId, String mcpTaskId, String pendingPrompt,
            String remoteBaseUrl, boolean asyncMcpInFlight);

    public static native void nativeClearPending(String sessionId);

    public static native void nativeParkGatedTool(String sessionId, String callId, String toolName,
            String argumentsJson, String hostTaskId, String originalUserQuery);

    public static native boolean nativeHasLiveOpen(String sessionId, String agentId);

    /** JSON array of other live {@code *-agent} tool names (empty on no live session). */
    public static native String nativeOtherLiveRemoteAgentIds(String sessionId, String excludeAgentId);

    public static native void nativeRegisterLiveOpenForTests(String sessionId, String callId,
            String toolName, String userQuery, String hostTaskId, int uaTurnSeq);

    public static native void nativeClearLiveOpenForTests(String sessionId);

    /** JSON of the handoff force-finish result map (rust-authoritative). */
    public static native String nativeHandoffForceFinishResult();

    /**
     * Merge global state into the live Rust duplex session (DemoA2aScopeRail writeback).
     */
    public static native void nativeUpdateStateBySessionId(String sessionId, String stateJson);

    /**
     * Dual-write barge supersede into the Rust process-wide
     * {@code SupersededHostTaskStore} so the rust React loop cooperative-finish
     * path sees abandoned/superseded marks made by Java rails (JNI sessions do
     * not share Java store state with rust).
     */
    public static native void nativeMarkSuperseded(
            String sessionId, String hostTaskId, String abandonedCallId);

    /**
     * Whether Rust {@code InFlightDelegationRegistry} marked a barge T*A*
     * placeholder for {@code callId} (JVM registry is a separate map).
     */
    public static native boolean nativeHadPlaceholder(String sessionId, String callId);

    /** Whether Rust {@code SupersededHostTaskStore} abandoned {@code callId}. */
    public static native boolean nativeIsAbandonedCall(String sessionId, String callId);

    /** Whether Rust {@code SupersededHostTaskStore} superseded {@code hostTaskId}. */
    public static native boolean nativeIsHostSuperseded(String sessionId, String hostTaskId);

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
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniAgentSessionApi.create serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void updateState(String handle, Map<String, Object> state) {
        try {
            nativeUpdateState(handle, MAPPER.writeValueAsString(state));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniAgentSessionApi.updateState serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void writeStream(String handle, Object data) {
        try {
            nativeWriteStream(handle, MAPPER.writeValueAsString(data));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniAgentSessionApi.writeStream serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void preRun(String handle, Object inputs) {
        try {
            nativePreRun(handle, inputs != null ? MAPPER.writeValueAsString(inputs) : "null");
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniAgentSessionApi.preRun serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }
}
