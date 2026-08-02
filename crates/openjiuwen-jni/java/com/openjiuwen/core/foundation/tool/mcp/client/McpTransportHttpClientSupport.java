/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

import com.openjiuwen.core.common.security.SslUtils;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;

import java.net.http.HttpClient;

/**
 * Builds {@link HttpClient.Builder} instances for MCP SDK HTTP transports with per-server TLS settings.
 */
public final class McpTransportHttpClientSupport {

    private McpTransportHttpClientSupport() {
    }

    /**
     * Creates an HTTP client builder configured from {@link McpServerConfig} TLS fields.
     *
     * @param config MCP server configuration (may be null)
     * @return builder with SSL applied for {@code https://} URLs when configured
     */
    public static HttpClient.Builder buildClientBuilder(McpServerConfig config) {
        HttpClient.Builder builder = HttpClient.newBuilder()
                .version(HttpClient.Version.HTTP_1_1);
        if (config == null || config.getServerPath() == null || config.getServerPath().isBlank()) {
            return builder;
        }
        SslUtils.configureHttpClientSsl(
                builder,
                config.getServerPath(),
                config.isVerifySsl(),
                config.getSslCert());
        return builder;
    }
}
