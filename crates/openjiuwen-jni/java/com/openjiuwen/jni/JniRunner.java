package com.openjiuwen.jni;

/**
 * JNI bridge for the Rust {@code Runner} lifecycle (step 3d-3).
 *
 * <p>The Java {@link com.openjiuwen.core.runner.Runner} facade routes
 * {@code start()} / {@code stop()} / {@code release(sessionId)} through here
 * so the actual lifecycle flag flips + checkpointer release run in Rust on the
 * tokio runtime. The Java side is a thin glue layer (core rule: Rust implements
 * behavior, Java only delegates).
 *
 * <p>Static utility — the native methods take no instance handle (the Rust
 * {@code Runner} is itself a process-global singleton).
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad} via
 * {@code register_runner_methods}. Until then they raise
 * {@link UnsatisfiedLinkError}.
 */
public final class JniRunner {

    static {
        NativeLibLoader.load();
    }

    private JniRunner() {
    }

    /**
     * Mark the Rust Runner as started (idempotent flag flip).
     */
    public static native void nativeStart();

    /**
     * Mark the Rust Runner as stopped (idempotent flag flip).
     */
    public static native void nativeStop();

    /**
     * Whether the Rust Runner is currently started.
     */
    public static native boolean nativeIsStarted();

    /**
     * Release a session's checkpointer state (idempotent; unknown session is a no-op).
     *
     * @param sessionId the session id to release (empty → no-op)
     */
    public static native void nativeRelease(String sessionId);
}
