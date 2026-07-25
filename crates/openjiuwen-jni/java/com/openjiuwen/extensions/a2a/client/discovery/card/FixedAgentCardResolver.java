/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import org.a2aproject.sdk.spec.AgentCard;

/**
 * Returns a fixed {@link AgentCard} regardless of the requested agent name.
 */
public class FixedAgentCardResolver implements AgentCardResolver {

    private final AgentCard agentCard;

    private FixedAgentCardResolver(AgentCard agentCard) {
        this.agentCard = agentCard;
    }

    @Override
    public AgentCard getAgentCard(String agentName) {
        return agentCard;
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {

        private AgentCard agentCard;

        public Builder agentCard(AgentCard agentCard) {
            this.agentCard = agentCard;
            return this;
        }

        public FixedAgentCardResolver build() {
            if (agentCard == null) {
                throw new IllegalArgumentException("agentCard is required");
            }
            return new FixedAgentCardResolver(agentCard);
        }
    }
}
