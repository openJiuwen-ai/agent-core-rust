package com.openjiuwen.jni;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * JNI-backed A2A server - bridges to the Rust axum A2A server
 * ({@code openjiuwen_core::extension::a2a::server::serve_with_shutdown}) via
 * native methods on {@code com.openjiuwen.jni}.
 *
 * <p>Stage B-1: replaces the SDK server transport ({@code JSONRPCHandler} /
 * {@code JsonRpcTransportWrapper}) with a Rust-native axum server started by
 * {@code nativeServe}. The executor on the Rust side
 * ({@code RustA2aExecutor}) resolves {@code agent_id} against the Rust agent
 * registry (controller first, then react) - the same path
 * {@code JniRunner.nativeRunAgent} uses - so agent execution already runs in
 * Rust without going back through Java.
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeServe(agentCardJson, configJson)} -> {@code long handle} (0 on error)</li>
 *   <li>{@code nativeShutdown(handle)} -> {@code void}</li>
 * </ul>
 *
 * <p>{@code agentCardJson}: the local spec
 * {@code com.openjiuwen.extensions.a2a.spec.AgentCard} POJO serialized camelCase
 * (14 fields). {@code configJson}: {@code {"agent_id":"navi","host":"0.0.0.0",
 * "port":8083}}.
 *
 * <p>Lifecycle: {@link #shutdown()} (or JVM shutdown hook) sends the axum
 * graceful-shutdown signal and awaits the serve task's exit.
 */
public class JniA2aServer {

    private static final Logger log = LoggerFactory.getLogger(JniA2aServer.class);

    static {
        NativeLibLoader.load();
    }

    private final long handle;

    public JniA2aServer(String agentCardJson, String configJson) {
        this.handle = nativeServe(agentCardJson, configJson);
        if (this.handle == 0) {
            throw new RuntimeException(
                    "JniA2aServer.nativeServe returned 0 (Rust setup failed - see Rust logs for "
                            + "card/config parse or bind error)");
        }
        log.info("JniA2aServer started: handle={}", handle);
    }

    // --- native methods (registered by Rust JNI_OnLoad) ---

    private native long nativeServe(String agentCardJson, String configJson);

    private native void nativeShutdown(long handle);

    /** The Rust server handle (non-zero for a live server). */
    public long getHandle() {
        return handle;
    }

    /**
     * Stop the Rust axum server: signals graceful-shutdown (drains in-flight
     * requests) and awaits the serve task's exit. Idempotent.
     */
    public void shutdown() {
        if (handle != 0) {
            nativeShutdown(handle);
            log.info("JniA2aServer shutdown: handle={}", handle);
        }
    }
}
