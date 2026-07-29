/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import io.modelcontextprotocol.client.transport.customizer.McpSyncHttpClientRequestCustomizer;
import io.modelcontextprotocol.common.McpTransportContext;

import java.net.URI;
import java.net.http.HttpRequest;
import java.util.Map;

/**
 * Applies {@link McpServerConfig#getAuthHeaders()} on every MCP HTTP request so auth can change at runtime.
 */
public final class McpDynamicAuthRequestCustomizer implements McpSyncHttpClientRequestCustomizer {

    private final McpServerConfig config;

    public McpDynamicAuthRequestCustomizer(McpServerConfig config) {
        this.config = config;
    }

    @Override
    public void customize(HttpRequest.Builder builder, String method, URI endpoint, String body,
                          McpTransportContext context) {
        if (config == null) {
            return;
        }
        Map<String, String> authHeaders = config.getAuthHeaders();
        if (authHeaders == null || authHeaders.isEmpty()) {
            return;
        }
        for (Map.Entry<String, String> entry : authHeaders.entrySet()) {
            if (entry.getKey() != null && entry.getValue() != null) {
                builder.header(entry.getKey(), entry.getValue());
            }
        }
    }
}
