package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Map;

/**
 * JNI bridge shell for Rust {@code AgentSessionApi} (the agent session surface).
 *
 * <p><b>Stage 2.1 verification (2026-07-24): NOT WIRED — deferred to stage 5.</b>
 * The native methods declared here are <b>not registered</b> in Rust {@code JNI_OnLoad}
 * (there is no {@code jni_agent_session.rs}; calls raise {@link UnsatisfiedLinkError}).
 * The Rust {@code AgentSessionApi} struct at {@code session/agent_session.rs} (1308 LOC,
 * 79 pub fn) is a parallel orphan impl with no Java bridge and no Rust-internal
 * consumer. Both this shell and the Rust orphan are <b>preserved as-is</b> as a wiring
 * reserve for stage 5 (singleagent sink), and are intentionally not connected in stage 2.
 *
 * <p><b>Why not wire in stage 2</b> (source-verified controller→session consumer chain):
 * the real consumers of {@code AgentSessionApi}/{@code TaskScopedAgentSessionApi} are the
 * Java controller (stage 3) + Java singleagent (stage 5). Navi POI production path runs
 * fully in Java: {@code HostReActAgent} → {@code DuplexReActAgent.invokeController}
 * → Java {@code Controller.invoke} → Java {@code ReactLoop} (1615 LOC, pure Java).
 * The Rust {@code single_agent/react_agent.rs::react_loop_invoke} (592 LOC, real ReAct
 * loop) is a <b>separate</b> agent registration path ({@code JniReActAgent}) that navi
 * does not use. Across the Rust↔Java boundary, only {@code session_id: String} + event
 * JSON are passed (e.g. {@code JniEventHandler.handleInput(eventJson, session_id)} in
 * {@code controller_agent.rs:310}); Rust never receives a Java {@code AgentSessionApi}
 * object back. The controller only invokes 3 {@code Session} interface methods on the
 * Java session object — {@code getSessionId}/{@code getState}/{@code updateState}/
 * {@code writeStream} — all already implemented by the Rust {@code Session} minimal
 * struct ({@code session/session.rs:19}, 178 LOC, the active production path).
 * Wiring this shell in stage 2 would create a half-sunk bridge with no upstream
 * consumer (the 1.4 lesson: sinking ahead of the consumer stage = Rust dead code),
 * and would force dual state-graph synchronization (Java {@code TaskScopedAgentSessionApi}
 * overrides {@code writeStream} for task-scoped routing and reflects into private
 * fields {@code runState}/{@code emitter.isClosed} — all JVM-bound, cannot cross to
 * Rust without breaking the overrides).
 *
 * <p><b>Stage 5 plan</b>: when singleagent sinks the Java controller to Rust, the Java
 * session object graph converges with the Rust {@code Session} struct, and this shell
 * (or a redesigned bridge) gets wired then with a real consumer. If the dual-graph
 * problem proves intractable at stage 5, the bridge can be redesigned — not wiring now
 * does not block stage 5.
 *
 * <p>Original (pre-stage-2) design notes preserved below for reference:
 *
 * <p>The intended session behavior (state get/update/dump, stream write, pre/post-run
 * CAS-idempotent hooks, resetRunState, workflow session creation, interaction) would
 * live in Rust at {@code session/agent_session.rs}. The Java side would be a thin
 * delegation shell: serialize inputs to JSON, call the native method with a registry
 * handle, deserialize the result. Registry-id model: {@link #nativeCreate(String)}
 * would return a process-unique String id (Rust keeps an {@code Arc<AgentSessionApi>}
 * in a global registry); {@link #nativeDispose(String)} drops the entry. Only the
 * production-exercised subset was scoped: ctor, {@code getSessionId}/{@code getState}/
 * {@code updateState}/{@code writeStream}/{@code getInner}/{@code resetRunState}/
 * {@code streamIterator}/{@code preRun}; unused methods ({@code postRun}/{@code interact}/
 * {@code writeCustomStream}/{@code writeTraceStream}/{@code streamOutput}/
 * {@code createWorkflowSession}/{@code getEnv*}/{@code getAgent*}/{@code dumpState})
 * not bridged — the TaskScoped subclass overrides several and is the production entry.
 *
 * @see com.openjiuwen.core.session.AgentSessionApi
 * @see com.openjiuwen.core.session.TaskScopedAgentSessionApi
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
