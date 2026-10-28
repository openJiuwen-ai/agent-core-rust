/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import com.fasterxml.jackson.annotation.JsonInclude;
import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

/**
 * MCP (Model Context Protocol) server configuration.
 * <p>
 * Mirrors Python's {@code McpServerConfig} model.
 */
@Data
@Builder(toBuilder = true)
@NoArgsConstructor
@AllArgsConstructor
@JsonInclude(JsonInclude.Include.NON_NULL)
public class McpServerConfig {

    /** Unique server identifier. */
    @Builder.Default
    private String serverId = UUID.randomUUID().toString().replace("-", "");

    /** Server display name. */
    private String serverName;

    /** Server path or URL. */
    private String serverPath;

    /** Client type (e.g., "sse", "stdio"). */
    @Builder.Default
    private String clientType = "sse";

    /** Additional parameters. */
    @Builder.Default
    private Map<String, Object> params = new HashMap<>();

    /** Authentication headers. */
    @Builder.Default
    private Map<String, String> authHeaders = new HashMap<>();

    /** Authentication query parameters. */
    @Builder.Default
    private Map<String, String> authQueryParams = new HashMap<>();

    /** Whether to verify the remote TLS certificate chain (HTTPS only). */
    @Builder.Default
    private boolean verifySsl = true;

    /** Optional CA certificate path (PEM) for custom trust when {@link #verifySsl} is true. */
    private String sslCert;

    /** Constant for no timeout. */
    public static final float NO_TIMEOUT = -1;
}
