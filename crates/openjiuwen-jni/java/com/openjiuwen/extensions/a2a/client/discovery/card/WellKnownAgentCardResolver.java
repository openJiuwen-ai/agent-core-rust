/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import com.openjiuwen.jni.JniA2aClient;
import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.spec.AgentCard;

import java.util.Map;

/**
 * Resolves {@link AgentCard} via the A2A Well-Known URI — **thin shell**.
 *
 * <p>The HTTP fetch + auth-header injection + 30s timeout is sunk to Rust
 * ({@code openjiuwen_core::extension::a2a::discovery::fetch_well_known_agent_card},
 * backed by {@code reqwest}); this Java class only hydrates the returned JSON
 * into the SDK {@link AgentCard} via {@link JsonUtil}. Mirrors the transport
 * wire boundary: Rust owns the network, Java owns SDK type hydration.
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
        String authHeadersJson = null;
        if (authHeaders != null && !authHeaders.isEmpty()) {
            try {
                authHeadersJson = JsonUtil.toJson(authHeaders);
            } catch (JsonProcessingException e) {
                throw new IllegalStateException("Failed to serialize auth headers for " + baseUrl, e);
            }
        }
        String body = JniA2aClient.fetchWellKnownAgentCard(
                baseUrl, agentCardPath, authHeadersJson, 30L);
        if (body == null || body.isBlank()) {
            throw new IllegalStateException("Failed to fetch A2A agent card from " + baseUrl
                    + ": Rust discovery returned null");
        }
        try {
            return JsonUtil.fromJson(body, AgentCard.class);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to parse A2A agent card from " + baseUrl, e);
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
