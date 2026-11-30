package com.openjiuwen.jni;

/**
 * JNI bridge for the in-memory checkpointer.
 *
 * <p>The session-state store ({@code sessionId -> state JSON}) lives in Rust at
 * {@code jni_inmemory_checkpointer.rs}, held behind a registry handle (mirrors
 * the {@code JniContextEngine} handle model). The Java
 * {@code InMemoryCheckpointer} is a thin delegator that serialises the
 * session's recoverable state to JSON and calls save/recover/release. No
 * behavioural logic lives in Java (core rule: Rust implements behaviour, Java
 * is a thin delegation glue layer).
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}.
 */
public final class JniInMemoryCheckpointer {

    static {
        NativeLibLoader.load();
    }

    private JniInMemoryCheckpointer() {
    }

    /**
     * Create a fresh in-memory state store in Rust and return its handle.
     *
     * @return a process-unique registry handle
     */
    public static native String nativeCreate();

    /**
     * Drop the store for {@code handle} from the Rust registry.
     *
     * @param handle the registry handle returned by {@link #nativeCreate()}
     */
    public static native void nativeDispose(String handle);

    /**
     * Persist {@code stateJson} under {@code sessionId} in the Rust store.
     *
     * @param handle    the registry handle
     * @param sessionId the session id key
     * @param stateJson the serialised recoverable state
     */
    public static native void nativeSave(String handle, String sessionId, String stateJson);

    /**
     * Recover the state JSON for {@code sessionId}.
     *
     * @param handle    the registry handle
     * @param sessionId the session id key
     * @return the serialised state, or the empty string when none is stored
     */
    public static native String nativeRecover(String handle, String sessionId);

    /**
     * Drop the state for {@code sessionId} from the Rust store.
     *
     * @param handle    the registry handle
     * @param sessionId the session id key
     */
    public static native void nativeRelease(String handle, String sessionId);
}
