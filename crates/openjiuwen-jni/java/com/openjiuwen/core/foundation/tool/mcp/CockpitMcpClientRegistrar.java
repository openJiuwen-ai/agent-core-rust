/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import com.openjiuwen.core.foundation.tool.mcp.sdk.CockpitSdkMcpClient;
import com.openjiuwen.core.foundation.tool.mcp.tasks.RustCapabilitiesMcpClient;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.lang.reflect.Field;
import java.util.function.Function;

/**
 * Registers official SDK-backed MCP clients with {@link McpClientFactory},
 * overriding core self-developed {@code streamable_http} and {@code sse} providers.
 *
 * <p>When running against <b>agent-core-rust</b>, also installs the
 * {@link RustCapabilitiesMcpClient} wrapper onto {@code ResourceMgr.MCP_TOOL_WRAPPER}
 * so every MCP client created by the core is task-capable (the Rust kernel's
 * {@code sendCustomRequest} is reachable via reflection from the adapter).
 * When running against <b>agent-core-java</b>, that field does not exist; the
 * lookup is skipped and MCP traffic continues to flow through
 * {@link CockpitSdkMcpClient} unchanged. One extension artifact runs under both.
 */
public final class CockpitMcpClientRegistrar {

    private static final Logger LOG = LoggerFactory.getLogger(CockpitMcpClientRegistrar.class);

    /** Fully-qualified core ResourceMgr — agent-core-rust declares MCP_TOOL_WRAPPER, agent-core-java does not. */
    private static final String RESOURCE_MGR_FQCN = "com.openjiuwen.core.runner.resourcemanager.ResourceMgr";
    private static final String WRAPPER_FIELD = "MCP_TOOL_WRAPPER";

    private static volatile boolean registered;

    private CockpitMcpClientRegistrar() {
    }

    /**
     * Idempotently replaces core default MCP HTTP transports with {@link CockpitSdkMcpClient},
     * and (agent-core-rust only) installs the {@link RustCapabilitiesMcpClient} wrapper.
     */
    public static void ensureRegistered() {
        if (registered) {
            return;
        }
        synchronized (CockpitMcpClientRegistrar.class) {
            if (registered) {
                return;
            }
            McpClientProvider provider = new CockpitSdkMcpClientProvider();
            McpClientFactory.register("streamable_http", provider);
            McpClientFactory.register("sse", provider);
            installRustCapabilitiesWrapper();
            registered = true;
        }
    }

    /**
     * Reflectively sets {@code ResourceMgr.MCP_TOOL_WRAPPER} to wrap each core
     * client in {@link RustCapabilitiesMcpClient}. Best-effort: no-op (with a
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
                if (client instanceof RustCapabilitiesMcpClient
                        || client instanceof com.openjiuwen.core.foundation.tool.mcp.sdk.CockpitSdkMcpClient) {
                    return client;
                }
                try {
                    return new RustCapabilitiesMcpClient(client);
                } catch (Throwable t) {
                    // sendCustomRequest not resolvable on this client (e.g. agent-core-java
                    // runtime where the method genuinely is absent) — fall back to bare client.
                    LOG.warn("[MCP-WRAPPER] could not wrap {} ({}); using bare client",
                            client.getClass().getSimpleName(), t.toString());
                    return client;
                }
            };
            field.set(null, wrapper);
            LOG.info("[MCP-WRAPPER] installed RustCapabilitiesMcpClient wrapper on ResourceMgr.MCP_TOOL_WRAPPER");
        } catch (ClassNotFoundException | NoSuchFieldException e) {
            LOG.debug("[MCP-WRAPPER] ResourceMgr.MCP_TOOL_WRAPPER not present on this core ({}); "
                    + "agent-core-java path — MCP flows through CockpitSdkMcpClient unchanged", e.toString());
        } catch (Throwable e) {
            LOG.warn("[MCP-WRAPPER] failed to install RustCapabilitiesMcpClient wrapper; "
                    + "MCP clients will be used bare (no task capabilities)", e);
        }
    }

    private static final class CockpitSdkMcpClientProvider implements McpClientProvider {
        @Override
        public String typeName() {
            return "cockpit_sdk";
        }

        @Override
        public McpClient create(McpServerConfig config) {
            return new CockpitSdkMcpClient(config);
        }
    }
}
