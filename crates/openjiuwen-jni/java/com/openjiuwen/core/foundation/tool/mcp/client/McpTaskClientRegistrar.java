/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

/**
 * No-op registration hook kept for API compatibility with the Java gold kernel.
 *
 * <p>On the Rust backend every MCP client is created by {@code
 * OfficialMcpClientFactory.create} (called directly from {@code
 * ResourceMgr.registerMcpServer}), which returns a {@link
 * com.openjiuwen.jni.JniMcpClient} backed by the Rust {@code build_client}
 * transport dispatch. That path never consults {@code McpClientFactory}'s
 * provider registry, so the former {@code SdkMcpClient} registration for
 * {@code streamable_http} / {@code sse} was never reachable — it has been
 * removed together with the SDK-backed client itself (logic lives in Rust
 * {@code foundation/tool/mcp/}: {@code streamable_http_client.rs},
 * {@code sse_client.rs}, {@code stdio_client.rs}).
 *
 * <p>Task-RPC capability is implemented in Rust ({@code McpTaskClient} +
 * {@code AsyncMcpTool}) after {@code JniRunner.nativeRegisterMcpTools} registers
 * native tool instances. {@code JniMcpClient} is transport-only.
 *
 * <p>The class and {@link #ensureRegistered()} remain because callers in this
 * shell ({@code DuplexAbilityManager} static init, {@code
 * JiuwenA2aExtensionBootstrap#initialize}) mirror the gold kernel's call sites
 * and must keep compiling unchanged.
 */
public final class McpTaskClientRegistrar {

    private McpTaskClientRegistrar() {
    }

    /**
     * No-op on the Rust backend — transport providers are resolved natively.
     */
    public static void ensureRegistered() {
        // Intentionally empty: see class javadoc.
    }
}
