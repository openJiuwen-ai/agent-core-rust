/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.Objects;
import java.util.function.Supplier;

/**
 * Thin-shell Phase-2 seam for {@link DuplexControllerApi}.
 *
 * <p>Call sites (delegation rails / publishers) go through this proxy so we can
 * later swap {@code publish*} and {@code getConfig} onto rust JNI without
 * touching every rail. Today:
 * <ul>
 *   <li>{@link #getConfig()} — live Java configure snapshot (dual-track with rust
 *       via {@code DuplexReActAgent.configure})</li>
 *   <li>{@code publish*} — forward to the Java {@code DuplexController} while its
 *       event queue is still the Java-side delivery path</li>
 * </ul>
 *
 * <p>Does <b>not</b> extend {@code Controller}; MCP async kwargs that need
 * {@code instanceof Controller} keep using {@code getController()}.
 */
public final class DuplexControllerApiProxy implements DuplexControllerApi {

    private final Supplier<ControllerConfig> configSupplier;
    private final DuplexControllerApi publishDelegate;

    public DuplexControllerApiProxy(
            Supplier<ControllerConfig> configSupplier,
            DuplexControllerApi publishDelegate) {
        this.configSupplier = Objects.requireNonNull(configSupplier, "configSupplier");
        this.publishDelegate = Objects.requireNonNull(publishDelegate, "publishDelegate");
    }

    @Override
    public ControllerConfig getConfig() {
        return configSupplier.get();
    }

    @Override
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        publishDelegate.publishBackgroundDelegationComplete(session, payload);
    }

    @Override
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter queryFormatter) {
        publishDelegate.publishBackgroundDelegationComplete(session, payload, queryFormatter);
    }

    @Override
    public void publishRemoteDelegationProgress(
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        publishDelegate.publishRemoteDelegationProgress(session, payload);
    }

    @Override
    public void publishMcpAsyncTaskProgress(
            AgentSessionApi session,
            McpAsyncTaskProgressPayload payload) {
        publishDelegate.publishMcpAsyncTaskProgress(session, payload);
    }
}
