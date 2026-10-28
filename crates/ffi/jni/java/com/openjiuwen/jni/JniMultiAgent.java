package com.openjiuwen.jni;

/**
 * JNI holder for the core multi-agent team runtime.
 *
 * <p>All methods take/return JSON strings. The lifecycle is:
 * {@code nativeCreate(teamSpec)} → {@code nativeAddAgent} ×n →
 * {@code nativeInvoke}/{@code nativeStream} → {@code nativeDestroy}.
 *
 * <p>Team execution uses standalone sessions; multi-turn continuation is driven
 * by {@code message.conversation_id}. The hierarchical (msgbus) team is the
 * master/slave path (supervisor + worker agents); {@code handoff} is accepted
 * for parity/testing. {@code hierarchical_tools} is not supported.
 */
public final class JniMultiAgent {

    static {
        NativeLibLoader.load();
    }

    private JniMultiAgent() {
    }

    public static native String nativeApiVersion();

    /** Create a team from {@code {"apiVersion":1,"kind":...,"card":...,"config":...}}. */
    public static native String nativeCreate(String specJson);

    /**
     * Selected agent runtime for a team ({@code {"result_type":"ok",
     * "agentRuntime":"react"|"duplex"}}).
     */
    public static native String nativeAgentRuntime(long handle);

    /** Add a {@code react} or {@code supervisor} member. */
    public static native String nativeAddAgent(long handle, String memberJson);

    /** Run one turn (blocking); returns {@code {"result_type":"result","result":...}}. */
    public static native String nativeInvoke(long handle, String messageJson);

    /** Stream supervisor frames through {@link JniStreamCallback}, ending with {@code stream_end}. */
    public static native String nativeStream(long handle, String messageJson,
                                             JniStreamCallback callback);

    public static native String nativeListAgents(long handle);

    public static native String nativeGetCard(long handle);

    /** Remove the handle; in-flight invoke/stream is not interrupted. Idempotent. */
    public static native String nativeDestroy(long handle);
}
