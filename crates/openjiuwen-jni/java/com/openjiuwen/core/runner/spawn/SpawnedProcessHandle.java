/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.spawn;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniSpawnHandle;

/**
 * SpawnedProcessHandle - a handle to a spawned child process (rust-backend
 * wrapper shell).
 *
 * <p>Mirrors agent-core-java's {@code SpawnedProcessHandle} behavioral API
 * (isAlive / sendMessage / receiveMessage / shutdown / forceKill /
 * waitForCompletion / health-check) but delegates each call to the Rust
 * {@code SpawnedProcessHandle} (held as a native pointer) via
 * {@link JniSpawnHandle}. The Rust side owns the child process + its stdio
 * pipes + the health-check thread; this Java handle only carries the pointer +
 * the {@link SpawnConfig}.
 *
 * <p><b>Rust-backend divergence from the java parity class:</b> the java
 * parity class exposes {@code @Getter} fields for {@code process},
 * {@code stdin}, {@code stdout}, {@code stderr}, {@code ioLock} (java IO
 * objects). In the rust backend the child process + its pipes live in Rust, so
 * those getters are stubbed to {@code null} here - they have no java-side
 * representation. The behavioral methods (the ones callers actually use) are
 * preserved. A new {@link #release()} is added to free the Rust handle (the
 * java parity class relies on process exit for cleanup).
 *
 * <p>Core rule: Rust implements behavior; this Java shell only delegates.
 */
public class SpawnedProcessHandle {

    private static final ObjectMapper OBJECT_MAPPER = new ObjectMapper();

    /** Sentinel for "no exit code yet" from the Rust side (maps to java null). */
    private static final int NO_EXIT_CODE = Integer.MIN_VALUE;

    /** The Rust {@code SpawnedProcessHandle} pointer (0 after {@link #release()}). */
    private long nativePtr;

    private final SpawnConfig config;

    /** A caller-registered unhealthy callback (dormant - not wired to Rust in B1). */
    private Runnable onUnhealthy;

    SpawnedProcessHandle(long nativePtr, SpawnConfig config) {
        this.nativePtr = nativePtr;
        this.config = config != null ? config : new SpawnConfig();
    }

    /** The spawn config in effect (mirrors the java parity {@code @Getter}). */
    public SpawnConfig getConfig() {
        return config;
    }

    /** The process id (sourced from the Rust handle - single source of truth). */
    public String getProcessId() {
        return requirePtr() != 0L ? JniSpawnHandle.nativeSpawnHandleGetProcessId(requirePtr()) : null;
    }

    /** The java {@code Process} (stub - Rust owns the child; returns null). */
    public Process getProcess() {
        return null;
    }

    /** The child stdin writer (stub - Rust owns the pipe; returns null). */
    public java.io.BufferedWriter getStdin() {
        return null;
    }

    /** The child stdout reader (stub - Rust owns the pipe; returns null). */
    public java.io.BufferedReader getStdout() {
        return null;
    }

    /** The child stderr reader (stub - Rust owns the pipe; returns null). */
    public java.io.BufferedReader getStderr() {
        return null;
    }

    /** The IO lock (stub - Rust serializes IO internally; returns null). */
    public Object getIoLock() {
        return null;
    }

    /** Whether the child process is still alive. */
    public boolean isAlive() {
        return requirePtr() != 0L && JniSpawnHandle.nativeSpawnHandleIsAlive(requirePtr());
    }

    /** The child OS pid, or null if unavailable (Rust could not read it). */
    public Long getPid() {
        if (requirePtr() == 0L) {
            return null;
        }
        long pid = JniSpawnHandle.nativeSpawnHandleGetPid(requirePtr());
        return pid > 0L ? pid : null;
    }

    /** The child exit code, or null if it is still running / not yet exited. */
    public Integer getExitCode() {
        if (requirePtr() == 0L) {
            return null;
        }
        int code = JniSpawnHandle.nativeSpawnHandleGetExitCode(requirePtr());
        return code == NO_EXIT_CODE ? null : code;
    }

    /** Whether the child is healthy (alive + health-check passing). */
    public boolean isHealthy() {
        return requirePtr() != 0L && JniSpawnHandle.nativeSpawnHandleIsHealthy(requirePtr());
    }

    /** Send a protocol message to the child's stdin. */
    public void sendMessage(Message message) {
        if (!isAlive()) {
            throw new IllegalStateException("Process " + getProcessId() + " is not running");
        }
        try {
            String msgJson = OBJECT_MAPPER.writeValueAsString(message);
            JniSpawnHandle.nativeSpawnHandleSendMessage(requirePtr(), msgJson);
        } catch (com.fasterxml.jackson.core.JsonProcessingException jsonException) {
            throw new IllegalStateException("Failed to serialize message for process " + getProcessId(), jsonException);
        }
    }

    /** Read the next protocol message from the child's stdout (blocks). */
    public Message receiveMessage() {
        String msgJson = JniSpawnHandle.nativeSpawnHandleReceiveMessage(requirePtr());
        if (msgJson == null || msgJson.isEmpty()) {
            return null;
        }
        try {
            return OBJECT_MAPPER.readValue(msgJson, Message.class);
        } catch (com.fasterxml.jackson.core.JsonProcessingException jsonException) {
            throw new IllegalStateException(
                    "Failed to deserialize message from process " + getProcessId(), jsonException);
        }
    }

    /** Read one stderr line if available, else null (non-blocking). */
    public String readStderrLine() {
        return JniSpawnHandle.nativeSpawnHandleReadStderrLine(requirePtr());
    }

    /** Start the health-check loop with the config default interval. */
    public void startHealthCheck() {
        startHealthCheck(null);
    }

    /** Start the health-check loop with an explicit interval (null = config default). */
    public synchronized void startHealthCheck(Double intervalSeconds) {
        double interval = intervalSeconds != null ? intervalSeconds : config.getHealthCheckInterval();
        JniSpawnHandle.nativeSpawnHandleStartHealthCheck(requirePtr(), interval);
    }

    /** Stop the health-check loop. */
    public synchronized void stopHealthCheck() {
        JniSpawnHandle.nativeSpawnHandleStopHealthCheck(requirePtr());
    }

    /** Whether the health-check loop is currently running. */
    public boolean isHealthCheckRunning() {
        return JniSpawnHandle.nativeSpawnHandleIsHealthCheckRunning(requirePtr());
    }

    /** Gracefully shut down the child (SHUTDOWN -> SHUTDOWN_ACK/timeout -> force). */
    public boolean shutdown(Double timeoutSeconds) {
        double timeout = timeoutSeconds != null ? timeoutSeconds : config.getShutdownTimeout();
        return JniSpawnHandle.nativeSpawnHandleShutdown(requirePtr(), timeout);
    }

    /** Forcibly kill the child (SIGKILL). */
    public void forceKill() {
        JniSpawnHandle.nativeSpawnHandleForceKill(requirePtr());
    }

    /** Wait for the child to exit and return its exit code (-1 if interrupted). */
    public int waitForCompletion() {
        return JniSpawnHandle.nativeSpawnHandleWaitForCompletion(requirePtr());
    }

    /**
     * Register an unhealthy callback. <b>Dormant in B1</b>: the callback is
     * stored on the Java side but not wired to the Rust health-check loop (the
     * Rust side has its own {@code on_unhealthy} hook; bridging a Java
     * {@code Runnable} to it is deferred until a consumer needs it).
     */
    public void setOnUnhealthy(Runnable onUnhealthy) {
        this.onUnhealthy = onUnhealthy;
    }

    /** Set the max consecutive health-check failures before the unhealthy callback fires. */
    public void setMaxHealthFailures(int maxHealthFailures) {
        JniSpawnHandle.nativeSpawnHandleSetMaxHealthFailures(requirePtr(), Math.max(1, maxHealthFailures));
    }

    /**
     * Release the Rust handle. After this call the handle is unusable. Idempotent.
     */
    public void release() {
        long ptr = nativePtr;
        if (ptr != 0L) {
            nativePtr = 0L;
            JniSpawnHandle.nativeSpawnHandleRelease(ptr);
        }
    }

    private long requirePtr() {
        return nativePtr;
    }
}
