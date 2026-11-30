/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClient;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientProvider;
import com.openjiuwen.core.singleagent.schema.AgentCard;

/**
 * SPI provider that exposes the enhanced SDK-backed {@link A2ARemoteClient}.
 */
public final class JiuwenA2aRemoteClientProvider implements RemoteClientProvider {

    @Override
    public String typeName() {
        return "A2A";
    }

    @Override
    public RemoteClient create(RemoteClientConfig config) {
        Object card = config != null && config.getKwargs() != null ? config.getKwargs().get("card") : null;
        if (card instanceof AgentCard agentCard) {
            return JiuwenA2aRemoteClientFactory.createA2a(config, agentCard);
        }
        return new A2ARemoteClient(config);
    }
}
