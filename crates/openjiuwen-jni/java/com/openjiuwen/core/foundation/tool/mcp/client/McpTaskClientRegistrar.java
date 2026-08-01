/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpClientProvider;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.McpClientFactory;

/**
 * Registers official SDK-backed MCP clients with {@link McpClientFactory},
 * overriding core self-developed {@code streamable_http} and {@code sse}
 * providers.
 *
 * <p>Task-RPC capabilities ({@link
 * com.openjiuwen.core.foundation.tool.mcp.task.McpTaskClientCapabilities}) are
 * now wired <b>directly</b>: both {@link SdkMcpClient} (HTTP/SSE transports)
 * and {@link com.openjiuwen.jni.JniMcpClient} (Rust stdio transport) implement
 * the interface themselves, so the former {@code RustTaskMcpClient} reflection
 * wrapper and the {@code ResourceMgr.MCP_TOOL_WRAPPER} indirection are no
 * longer needed - the wrapper field stays at its identity default and every
 * MCP client created by the core is task-capable on its own.
 */
public final class McpTaskClientRegistrar {

    private static volatile boolean registered;

    private McpTaskClientRegistrar() {
    }

    /**
     * Idempotently replaces core default MCP HTTP transports with {@link SdkMcpClient}.
     */
    public static void ensureRegistered() {
        if (registered) {
            return;
        }
        synchronized (McpTaskClientRegistrar.class) {
            if (registered) {
                return;
            }
            McpClientProvider provider = new DuplexSdkMcpClientProvider();
            McpClientFactory.register("streamable_http", provider);
            McpClientFactory.register("sse", provider);
            registered = true;
        }
    }

    private static final class DuplexSdkMcpClientProvider implements McpClientProvider {
        @Override
        public String typeName() {
            return "duplex_sdk";
        }

        @Override
        public McpClient create(McpServerConfig config) {
            // Disabled until openjiuwen agent-core-java picks up 147d07f12f
            // (ResourceMgr.markMcpToolServerNeedsRefresh - deferred tools/list refresh after reconnect).
            // String serverId = config.getServerId();
            // Runnable onReconnect = () -> Runner.resourceMgr().markMcpToolServerNeedsRefresh(serverId);
            // return new SdkMcpClient(config, onReconnect);
            return new SdkMcpClient(config);
        }
    }
}
