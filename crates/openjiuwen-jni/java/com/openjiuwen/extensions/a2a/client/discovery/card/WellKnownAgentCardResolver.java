/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.spec.AgentCard;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.Map;

/**
 * Resolves {@link AgentCard} via the A2A Well-Known URI (native {@link HttpClient}
 * fetch; previously used the SDK {@code A2ACardResolver}, dropped in 2.7 to remove
 * the last {@code org.a2aproject.sdk.client.*} reference).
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
        String base = baseUrl.endsWith("/") ? baseUrl.substring(0, baseUrl.length() - 1) : baseUrl;
        String path = (agentCardPath != null && !agentCardPath.isBlank()) ? agentCardPath
                : "/.well-known/agent-card.json";
        String url = base + (path.startsWith("/") ? path : "/" + path);
        try {
            HttpRequest.Builder reqBuilder = HttpRequest.newBuilder()
                    .uri(URI.create(url))
                    .timeout(Duration.ofSeconds(30))
                    .GET();
            if (authHeaders != null) {
                authHeaders.forEach((k, v) -> {
                    if (k != null && !k.isBlank() && v != null) {
                        reqBuilder.header(k, v);
                    }
                });
            }
            HttpResponse<String> resp = HttpClient.newHttpClient().send(
                    reqBuilder.build(), HttpResponse.BodyHandlers.ofString());
            if (resp.statusCode() != 200) {
                throw new IllegalStateException("Failed to fetch A2A agent card from " + baseUrl
                        + ": HTTP " + resp.statusCode());
            }
            return JsonUtil.fromJson(resp.body(), AgentCard.class);
        } catch (IllegalStateException e) {
            throw e;
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to parse A2A agent card from " + baseUrl, e);
        } catch (Exception e) {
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
