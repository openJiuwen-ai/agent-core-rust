/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.spawn;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniSpawnHandle;

import java.util.Map;
import java.util.UUID;

/**
 * SpawnProcesses - subprocess-isolation entry (rust-backend wrapper shell).
 *
 * <p>Mirrors agent-core-java's {@code SpawnProcesses} signature but delegates
 * the actual process spawn + initial {@code INPUT} exchange to the Rust
 * {@code SpawnProcesses::spawn_process} via {@link JniSpawnHandle#nativeSpawnAgent}.
 * The Rust side routes by {@code agent_kind}: {@code class_agent} /
 * {@code team_agent} -> a java child ({@code ChildProcess}); {@code rust_agent}
 * -> the {@code openjiuwen-spawn} binary (B1, dormant - no current caller sends
 * {@code rust_agent}). For the java-child route the Rust side needs
 * {@code java.home} + {@code java.class.path}; they are passed from the host
 * JVM's system properties so the route works inside a JVM host without extra env
 * setup (pure-rust callers must provide {@code OPENJIUWEN_JAVA_HOME} /
 * {@code OPENJIUWEN_JAVA_CLASSPATH} env vars instead).
 *
 * <p>Core rule: Rust implements behavior; this Java shell only serializes the
 * config + inputs + delegates.
 */
public final class SpawnProcesses {
    private static final ObjectMapper OBJECT_MAPPER = new ObjectMapper();

    private SpawnProcesses() {
    }

    /**
     * Spawn a child process for agent isolation.
     *
     * @param agentConfig the agent config payload (from {@link SpawnAgentConfig#toPayload()})
     * @param inputs      the inputs map
     * @param config      optional spawn config (health-check / shutdown timeouts); null for defaults
     * @return a {@link SpawnedProcessHandle} backed by a Rust {@code SpawnedProcessHandle}
     */
    public static SpawnedProcessHandle spawnProcess(
            Map<String, Object> agentConfig,
            Map<String, Object> inputs,
            SpawnConfig config
    ) {
        String configJson = toJson(agentConfig != null ? agentConfig : Map.of());
        String inputsJson = toJson(inputs != null ? inputs : Map.of());
        String spawnConfigJson = config != null ? toJson(config) : null;
        // The java-child route needs java.home + java.class.path to launch the
        // ChildProcess JVM; pass them from the host JVM's system properties so
        // the Rust side can set them for the child without extra env setup.
        String javaHome = System.getProperty("java.home");
        String classpath = System.getProperty("java.class.path");
        long nativePtr = JniSpawnHandle.nativeSpawnAgent(
                configJson, inputsJson, spawnConfigJson, javaHome, classpath);
        if (nativePtr == 0L) {
            throw new IllegalStateException("Failed to spawn child process (Rust returned a null handle)");
        }
        return new SpawnedProcessHandle(nativePtr, config);
    }

    private static String toJson(Object value) {
        try {
            return OBJECT_MAPPER.writeValueAsString(value);
        } catch (JsonProcessingException jsonException) {
            throw new IllegalArgumentException("spawn payload must be JSON serializable", jsonException);
        }
    }
}
