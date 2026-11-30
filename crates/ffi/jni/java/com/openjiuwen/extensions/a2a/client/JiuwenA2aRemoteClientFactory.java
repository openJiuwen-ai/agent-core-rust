/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClient;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.Map;

/**
 * Factory for the enhanced A2A {@link RemoteClient} in openjiuwen_extension.
 */
public final class JiuwenA2aRemoteClientFactory {

    private JiuwenA2aRemoteClientFactory() {
    }

    public static RemoteClient createA2a(RemoteClientConfig config, AgentCard card) {
        return ExceptionBoundary.recover("a2a.createRemoteClient", t -> {
            if (t instanceof IllegalStateException ise) {
                throw ise;
            }
            throw ErrorHelper.buildError(
                    StatusCode.REMOTE_AGENT_EXECUTION_ERROR,
                    null,
                    t.getMessage(),
                    t,
                    Map.of(
                            "agent_id", config != null ? String.valueOf(config.getId()) : "",
                            "reason", "failed to instantiate enhanced A2A remote client"));
        }, () -> {
            if (hasAgentCardResolver(config)) {
                return new A2ARemoteClient(config);
            }
            return new A2ARemoteClient(config, card);
        });
    }

    private static boolean hasAgentCardResolver(RemoteClientConfig config) {
        if (config == null || config.getKwargs() == null) {
            return false;
        }
        return config.getKwargs().get("agentCardResolver") != null;
    }
}
