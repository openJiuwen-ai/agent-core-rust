/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import org.a2aproject.sdk.spec.AgentCard;

/**
 * Resolves {@link AgentCard} for a remote A2A agent.
 *
 * <p>Mirrors AgentScope's {@code AgentCardResolver}.
 */
public interface AgentCardResolver {

    /**
     * Resolves the agent card for the given agent name.
     *
     * @param agentName logical name of the remote agent
     * @return resolved agent card
     */
    AgentCard getAgentCard(String agentName);

    // ANDROID_PROFILE_BEGIN:l2
    /** Resolve agent cards via the A2A Well-Known URI at {@code baseUrl}. */
    static AgentCardResolver wellKnown(String baseUrl) {
        return WellKnownAgentCardResolver.builder().baseUrl(baseUrl).build();
    }
    // ANDROID_PROFILE_END
}
