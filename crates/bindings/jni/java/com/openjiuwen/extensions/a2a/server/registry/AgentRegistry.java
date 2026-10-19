/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.registry;

import com.openjiuwen.extensions.a2a.server.transport.TransportProperties;
import org.a2aproject.sdk.spec.AgentCard;

import java.util.List;

/**
 * Registers an A2A agent into an external registry.
 */
public interface AgentRegistry {

    /**
     * @return registry implementation name
     */
    String registryName();

    /**
     * Registers the agent card and exported transport endpoints.
     */
    void register(AgentCard agentCard, List<TransportProperties> transportProperties);
}
