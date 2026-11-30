/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import java.util.Iterator;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import java.util.LinkedHashMap;

/**
 * Extension point for executing a local agent behind an A2A server.
 * <p>
 * Mirrors AgentScope's {@code AgentRunner}, but uses openJiuwen {@code Map} inputs/outputs
 * instead of {@code Msg}/{@code Event}.
 * <p>
 * Deferred handoff settle defaults are no-ops so {@link OpenJiuwenA2aAgentExecutor} stays free of
 * core delegation types; {@link RunnerA2aAgentHandler} bridges to the Runner settle store.
 */
public interface A2aAgentHandler {

    /** Agent name used to build the published AgentCard. */
    String getAgentName();

    /** Agent description used to build the published AgentCard. */
    String getAgentDescription();

    /**
     * Agent id used to dispatch A2A JSON-RPC requests to the Rust transport
     * (resolved against the Rust controller/react agent registry by the thin
     * {@link com.openjiuwen.extensions.a2a.server.transport.JsonRpcTransportWrapper}
     * via {@code JniA2aServer.nativeHandleRequest}). {@code null} when this
     * handler does not route to a Rust agent.
     */
    default String getAgentId() {
        throw new IllegalStateException("getAgentId() returned no value");
    }

    /** Blocking invocation. */
    Map<String, Object> invoke(Map<String, Object> inputs, A2aRequestContext context) throws Exception;

    /** Streaming invocation. */
    Iterator<Map<String, Object>> stream(Map<String, Object> inputs, A2aRequestContext context) throws Exception;

    /** Cancel an in-flight task. */
    void cancel(String taskId);

    /** Whether a deferred handoff settle is registered for this A2A task id. */
    default boolean hasPendingDeferredHandoff(String a2aTaskId) {
        return false;
    }

    /**
     * Wait for a deferred handoff settle payload (or timeout / empty).
     *
     * @return settled payload, or {@code null}/empty when nothing is available
     */
    default Map<String, Object> awaitDeferredHandoff(
            String a2aTaskId, long timeout, TimeUnit unit) {
        return new LinkedHashMap<>();
    }

    /**
     * Re-arm a pending deferred handoff after publishing mid-flight
     * {@code delegation_progress} so a later terminal settle can still arrive.
     */
    default void rearmDeferredHandoff(String a2aTaskId) {
        // no-op
    }
}
