/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import java.util.Iterator;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * Default {@link A2aAgentHandler} — on the Rust backend a thin agent-identity
 * holder.
 *
 * <p><b>Execution is sunk to Rust.</b> This shell has no A2A agent executor:
 * inbound JSON-RPC goes {@code A2aJsonRpcController} → {@link
 * com.openjiuwen.extensions.a2a.server.transport.JsonRpcTransportWrapper} →
 * {@code JniA2aServer.nativeHandleRequest} → Rust {@code json_rpc_dispatch::handle_jsonrpc_request}
 * → {@code DefaultRequestHandler<RustA2aExecutor>}. The Rust executor
 * ({@code a2a_server_executor.rs}) owns what the Java gold kernel put in this
 * class: {@code drive_agent} / {@code drive_duplex_react_agent} mirror
 * {@code invoke}/{@code stream}, {@code cancel} (:114) mirrors the task-cancel
 * path, and {@code settle_duplex_stream_end} mirrors the deferred-handoff await.
 *
 * <p>What remains is the part the assembly path still reads: the agent id, name
 * and description. {@code OpenJiuwenA2aServer.create(String agentId, …)} wraps a
 * plain agent id in this handler (that is the factory the Spring starter calls),
 * {@code Builder#build()} reads {@link #getAgentId()} as the Rust dispatch key,
 * and {@link A2aAgentCardBuilder} reads name/description for the published
 * AgentCard.
 *
 * <p>The {@link A2aAgentHandler} execution methods are implemented as
 * unsupported/no-op rather than removed: the interface is the extension point
 * apps may implement, and keeping the contract identical to the Java gold kernel
 * means any such implementation still compiles against this shell. Nothing in
 * this shell calls them — grep for {@code handler.invoke} / {@code handler.stream}
 * returns no hits.
 */
public class RunnerA2aAgentHandler implements A2aAgentHandler {

    private final String agentId;
    private final String agentName;
    private final String agentDescription;

    public RunnerA2aAgentHandler(String agentId) {
        this(agentId, agentId, null);
    }

    public RunnerA2aAgentHandler(String agentId, String agentName, String agentDescription) {
        this.agentId = agentId;
        this.agentName = agentName != null ? agentName : agentId;
        this.agentDescription = agentDescription;
    }

    @Override
    public String getAgentId() {
        return agentId;
    }

    @Override
    public String getAgentName() {
        return agentName;
    }

    @Override
    public String getAgentDescription() {
        return agentDescription != null ? agentDescription : "";
    }

    // --- execution: sunk to the Rust executor, see class javadoc ---

    @Override
    public Map<String, Object> invoke(Map<String, Object> inputs, A2aRequestContext context) {
        throw executionSunk("invoke");
    }

    @Override
    public Iterator<Map<String, Object>> stream(Map<String, Object> inputs, A2aRequestContext context) {
        throw executionSunk("stream");
    }

    @Override
    public void cancel(String taskId) {
        // Rust `RustA2aExecutor::cancel` (a2a_server_executor.rs:114) emits the
        // Canceled task state; the former Java A2aTaskExecutionRegistry that this
        // method drove had no other caller and was removed with it.
    }

    @Override
    public boolean hasPendingDeferredHandoff(String a2aTaskId) {
        // Deferred settle lives in Rust (`settle_duplex_stream_end`); the Java
        // executor that consulted this is not part of this shell.
        return false;
    }

    @Override
    public Map<String, Object> awaitDeferredHandoff(String a2aTaskId, long timeout, TimeUnit unit) {
        return null;
    }

    @Override
    public void rearmDeferredHandoff(String a2aTaskId) {
        // no-op: see hasPendingDeferredHandoff
    }

    private static UnsupportedOperationException executionSunk(String method) {
        return new UnsupportedOperationException(
                "RunnerA2aAgentHandler." + method + " is not used on the Rust backend: A2A execution "
                        + "is handled by the Rust RustA2aExecutor behind JniA2aServer.nativeHandleRequest. "
                        + "This handler only carries the agent id/name/description for server assembly.");
    }
}
