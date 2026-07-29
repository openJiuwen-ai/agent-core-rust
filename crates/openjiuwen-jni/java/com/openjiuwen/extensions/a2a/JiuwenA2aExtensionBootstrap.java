/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a;

import com.openjiuwen.core.foundation.tool.mcp.client.McpTaskClientRegistrar;
import com.openjiuwen.core.foundation.llm.model_clients.ModelCallIdObservabilityRegistrar;
import com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientProvider;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientFactory;

/**
 * Registers enhanced A2A client/server extension hooks without modifying openjiuwen_src.
 */
public final class JiuwenA2aExtensionBootstrap {

    private static final JiuwenA2aRemoteClientProvider A2A_PROVIDER = new JiuwenA2aRemoteClientProvider();
    private static volatile boolean initialized;

    private JiuwenA2aExtensionBootstrap() {
    }

    /**
     * Idempotently override the built-in A2A {@link RemoteClientFactory} provider with the
     * SDK-backed implementation from this extension module.
     */
    public static void initialize() {
        if (initialized) {
            return;
        }
        synchronized (JiuwenA2aExtensionBootstrap.class) {
            if (initialized) {
                return;
            }
            RemoteClientFactory.register(A2A_PROVIDER.typeName(), A2A_PROVIDER);
            McpTaskClientRegistrar.ensureRegistered();
            ModelCallIdObservabilityRegistrar.ensureRegistered();
            initialized = true;
        }
    }

    static {
        initialize();
    }
}
