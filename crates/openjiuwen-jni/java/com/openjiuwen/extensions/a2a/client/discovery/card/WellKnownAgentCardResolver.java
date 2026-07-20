/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import org.a2aproject.sdk.client.http.A2ACardResolver;
import org.a2aproject.sdk.spec.A2AClientError;
import org.a2aproject.sdk.spec.AgentCard;

import java.util.Map;

/**
 * Resolves {@link AgentCard} via the A2A Well-Known URI.
 *
 * <p>See <a href="https://a2a-protocol.org/latest/topics/agent-discovery/#1-well-known-uri">Well-Known URI</a>.
 */
public class WellKnownAgentCardResolver implements AgentCardResolver {

    private final String baseUrl;
    private final String agentCardPath;
    private final Map<String, String> authHeaders;

    private WellKnownAgentCardResolver(
            String baseUrl, String agentCardPath, Map<String, String> authHeaders) {
        this.baseUrl = baseUrl;
        this.agentCardPath = agentCardPath;
        this.authHeaders = authHeaders;
    }

    @Override
    public AgentCard getAgentCard(String agentName) {
        try {
            A2ACardResolver.Builder builder = A2ACardResolver.builder().baseUrl(baseUrl);
            if (agentCardPath != null && !agentCardPath.isBlank()) {
                builder.agentCardPath(agentCardPath);
            }
            if (authHeaders != null && !authHeaders.isEmpty()) {
                builder.authHeaders(authHeaders);
            }
            return builder.build().getAgentCard();
        } catch (A2AClientError e) {
            throw new IllegalStateException("Failed to fetch A2A agent card from " + baseUrl, e);
        }
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {

        private String baseUrl;
        private String agentCardPath = "/.well-known/agent-card.json";
        private Map<String, String> authHeaders = Map.of();

        public Builder baseUrl(String baseUrl) {
            this.baseUrl = baseUrl;
            return this;
        }

        public Builder relativeCardPath(String relativeCardPath) {
            this.agentCardPath = relativeCardPath;
            return this;
        }

        public Builder authHeaders(Map<String, String> authHeaders) {
            this.authHeaders = authHeaders != null ? authHeaders : Map.of();
            return this;
        }

        public WellKnownAgentCardResolver build() {
            if (baseUrl == null || baseUrl.isBlank()) {
                throw new IllegalArgumentException("baseUrl is required");
            }
            return new WellKnownAgentCardResolver(baseUrl, agentCardPath, authHeaders);
        }
    }
}
