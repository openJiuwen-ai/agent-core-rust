/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

import com.openjiuwen.core.foundation.tool.mcp.client.SdkMcpClient;
import com.openjiuwen.core.foundation.tool.mcp.client.RustTaskMcpClient;
// import com.openjiuwen.core.runner.Runner; // needs core 147d07f12f (markMcpToolServerNeedsRefresh)
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.lang.reflect.Field;
import java.util.function.Function;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpClientProvider;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;

import com.openjiuwen.core.foundation.tool.mcp.McpClientFactory;
/**
 * Registers official SDK-backed MCP clients with {@link McpClientFactory},
 * overriding core self-developed {@code streamable_http} and {@code sse} providers.
 *
 * <p>When running against <b>agent-core-rust</b>, also installs the
 * {@link RustTaskMcpClient} wrapper onto {@code ResourceMgr.MCP_TOOL_WRAPPER}
 * so every MCP client created by the core is task-capable (the Rust kernel's
 * {@code sendCustomRequest} is reachable via reflection from the adapter).
 * When running against <b>agent-core-java</b>, that field does not exist; the
 * lookup is skipped and MCP traffic continues to flow through
 * {@link SdkMcpClient} unchanged. One extension artifact runs under both.
 */
public final class McpTaskClientRegistrar {

    private static final Logger LOG = LoggerFactory.getLogger(McpTaskClientRegistrar.class);

    /** Fully-qualified core ResourceMgr — agent-core-rust declares MCP_TOOL_WRAPPER, agent-core-java does not. */
    private static final String RESOURCE_MGR_FQCN = "com.openjiuwen.core.runner.resourcemanager.ResourceMgr";
    private static final String WRAPPER_FIELD = "MCP_TOOL_WRAPPER";

    private static volatile boolean registered;

    private McpTaskClientRegistrar() {
    }

    /**
     * Idempotently replaces core default MCP HTTP transports with {@link SdkMcpClient},
     * and (agent-core-rust only) installs the {@link RustTaskMcpClient} wrapper.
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
            installRustCapabilitiesWrapper();
            registered = true;
        }
    }

    /**
     * Reflectively sets {@code ResourceMgr.MCP_TOOL_WRAPPER} to wrap each core
     * client in {@link RustTaskMcpClient}. Best-effort: no-op (with a
     * debug log) when the field is absent — i.e. agent-core-java on the
     * classpath — so the same artifact is portable across both cores.
     */
    @SuppressWarnings("unchecked")
    private static void installRustCapabilitiesWrapper() {
        try {
            Class<?> resourceMgr = Class.forName(RESOURCE_MGR_FQCN);
            Field field = resourceMgr.getDeclaredField(WRAPPER_FIELD);
            field.setAccessible(true);
            Function<McpClient, McpClient> wrapper = client -> {
                if (client == null) {
                    return null;
                }
                // Don't double-wrap: a client already carrying the Rust capabilities
                // surface (or the SDK client that has them natively) passes through.
                if (client instanceof RustTaskMcpClient
                        || client instanceof com.openjiuwen.core.foundation.tool.mcp.client.SdkMcpClient) {
                    return client;
                }
                try {
                    return new RustTaskMcpClient(client);
                } catch (Throwable t) {
                    // sendCustomRequest not resolvable on this client (e.g. agent-core-java
                    // runtime where the method genuinely is absent) — fall back to bare client.
                    LOG.warn("[MCP-WRAPPER] could not wrap {} ({}); using bare client",
                            client.getClass().getSimpleName(), t.toString());
                    return client;
                }
            };
            field.set(null, wrapper);
            LOG.info("[MCP-WRAPPER] installed RustTaskMcpClient wrapper on ResourceMgr.MCP_TOOL_WRAPPER");
        } catch (ClassNotFoundException | NoSuchFieldException e) {
            LOG.debug("[MCP-WRAPPER] ResourceMgr.MCP_TOOL_WRAPPER not present on this core ({}); "
                    + "agent-core-java path — MCP flows through SdkMcpClient unchanged", e.toString());
        } catch (Throwable e) {
            LOG.warn("[MCP-WRAPPER] failed to install RustTaskMcpClient wrapper; "
                    + "MCP clients will be used bare (no task capabilities)", e);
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
            // (ResourceMgr.markMcpToolServerNeedsRefresh — deferred tools/list refresh after reconnect).
            // String serverId = config.getServerId();
            // Runnable onReconnect = () -> Runner.resourceMgr().markMcpToolServerNeedsRefresh(serverId);
            // return new SdkMcpClient(config, onReconnect);
            return new SdkMcpClient(config);
        }
    }
}


