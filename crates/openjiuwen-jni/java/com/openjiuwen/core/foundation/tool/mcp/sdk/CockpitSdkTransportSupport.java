/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.sdk;

import java.net.URI;
import java.net.URISyntaxException;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.Map;
import java.util.StringJoiner;

/**
 * Shared HTTP transport helpers for {@link CockpitSdkMcpClient}.
 */
final class CockpitSdkTransportSupport {

    record ParsedHttpTransportTarget(String baseUri, String endpoint) {
    }

    private CockpitSdkTransportSupport() {
    }

    static String normalizeClientType(String clientType) {
        if (clientType == null || clientType.isBlank()) {
            return "sse";
        }
        String normalized = clientType.toLowerCase(Locale.ROOT);
        return switch (normalized) {
            case "http", "streamable-http", "streamable_http" -> "streamable_http";
            default -> normalized;
        };
    }

    static ParsedHttpTransportTarget parseHttpTarget(String serverPath) {
        URI serverUri = URI.create(serverPath);
        String path = serverUri.getRawPath();
        if (path == null || path.isBlank() || "/".equals(path)) {
            return new ParsedHttpTransportTarget(
                    buildBaseUri(serverUri, "/"),
                    buildEndpointUri(".", serverUri.getRawQuery()));
        }
        int lastSlash = path.lastIndexOf('/');
        String basePath = lastSlash >= 0 ? path.substring(0, lastSlash + 1) : "/";
        String endpoint = path.substring(lastSlash + 1);
        if (endpoint.isBlank()) {
            endpoint = ".";
        }
        return new ParsedHttpTransportTarget(
                buildBaseUri(serverUri, basePath),
                buildEndpointUri(endpoint, serverUri.getRawQuery()));
    }

    static String withAuthQuery(String endpoint, Map<String, String> authQueryParams) {
        if (authQueryParams == null || authQueryParams.isEmpty()) {
            return endpoint;
        }
        StringJoiner joiner = new StringJoiner("&");
        for (Map.Entry<String, String> entry : authQueryParams.entrySet()) {
            joiner.add(URLEncoder.encode(entry.getKey(), StandardCharsets.UTF_8)
                    + "=" + URLEncoder.encode(entry.getValue(), StandardCharsets.UTF_8));
        }
        return endpoint + (endpoint.contains("?") ? "&" : "?") + joiner;
    }

    private static String buildBaseUri(URI serverUri, String path) {
        try {
            return new URI(serverUri.getScheme(), null, serverUri.getHost(), serverUri.getPort(), path, null, null)
                    .toASCIIString();
        } catch (URISyntaxException exception) {
            throw new IllegalArgumentException("Invalid MCP server URI: " + serverUri, exception);
        }
    }

    private static String buildEndpointUri(String path, String query) {
        try {
            return new URI(null, null, path, (query == null || query.isBlank()) ? null : query, null).toASCIIString();
        } catch (URISyntaxException exception) {
            throw new IllegalArgumentException("Invalid MCP endpoint path: " + path, exception);
        }
    }
}
