package com.openjiuwen.jni;

/**
 * JNI bridge for spawn-isolation (B1) - the rust analogue of java
 * {@code SpawnProcesses} + {@code SpawnedProcessHandle}.
 *
 * <p>{@link #nativeSpawnAgent} spawns the child process on the Rust side
 * (routing by {@code agent_kind}: java child vs the {@code openjiuwen-spawn}
 * binary) and returns a native pointer to the Rust {@code SpawnedProcessHandle}.
 * The {@code nativeSpawnHandle*} methods operate on that pointer (borrowed
 * immutably per call - the Rust handle's state is all behind
 * {@code Mutex}/{@code Arc}, so its methods are {@code &self}).
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad} via
 * {@code register_spawn_methods}. Until then they raise
 * {@link UnsatisfiedLinkError}.
 *
 * <p>Static utility - the handle pointer is passed as a {@code long} arg (there
 * is no java-side handle instance state on the Rust side beyond the pointer).
 */
public final class JniSpawnHandle {

    static {
        NativeLibLoader.load();
    }

    private JniSpawnHandle() {
    }

    /**
     * Spawn a child process for agent isolation.
     *
     * @param configJson       the agent config payload JSON
     * @param inputsJson       the inputs JSON
     * @param spawnConfigJson  optional spawn config JSON (null for defaults)
     * @param javaHome         the host JVM {@code java.home} (for the java-child route)
     * @param classpath        the host JVM {@code java.class.path} (for the java-child route)
     * @return a native pointer to the Rust {@code SpawnedProcessHandle}, or 0 on failure
     */
    public static native long nativeSpawnAgent(
            String configJson, String inputsJson, String spawnConfigJson, String javaHome, String classpath);

    /** The Rust handle's process id. */
    public static native String nativeSpawnHandleGetProcessId(long ptr);

    /** Whether the child is alive. */
    public static native boolean nativeSpawnHandleIsAlive(long ptr);

    /** The child OS pid (&gt;0), or 0 if unavailable. */
    public static native long nativeSpawnHandleGetPid(long ptr);

    /** The child exit code, or {@link Integer#MIN_VALUE} if not yet exited. */
    public static native int nativeSpawnHandleGetExitCode(long ptr);

    /** Whether the child is healthy (alive + health-check passing). */
    public static native boolean nativeSpawnHandleIsHealthy(long ptr);

    /** Send a protocol message (JSON) to the child's stdin. */
    public static native void nativeSpawnHandleSendMessage(long ptr, String msgJson);

    /**
     * Read the next protocol message from the child's stdout (blocks).
     *
     * @return the message JSON, or null if no message (EOF)
     */
    public static native String nativeSpawnHandleReceiveMessage(long ptr);

    /** Read one stderr line if available (non-blocking), or null. */
    public static native String nativeSpawnHandleReadStderrLine(long ptr);

    /** Start the health-check loop with the given interval (seconds). */
    public static native void nativeSpawnHandleStartHealthCheck(long ptr, double intervalSeconds);

    /** Stop the health-check loop. */
    public static native void nativeSpawnHandleStopHealthCheck(long ptr);

    /** Whether the health-check loop is running. */
    public static native boolean nativeSpawnHandleIsHealthCheckRunning(long ptr);

    /** Gracefully shut down the child (true if it exited cleanly within the timeout). */
    public static native boolean nativeSpawnHandleShutdown(long ptr, double timeoutSeconds);

    /** Forcibly kill the child. */
    public static native void nativeSpawnHandleForceKill(long ptr);

    /** Wait for the child to exit; returns its exit code (-1 if interrupted). */
    public static native int nativeSpawnHandleWaitForCompletion(long ptr);

    /** Set the max consecutive health-check failures before the unhealthy callback fires. */
    public static native void nativeSpawnHandleSetMaxHealthFailures(long ptr, int maxFailures);

    /** Release (free) the Rust handle. Idempotent; the handle is unusable after. */
    public static native void nativeSpawnHandleRelease(long ptr);
}
