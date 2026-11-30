/*
 * agent-core-rust - API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.foundation.tool.mcp.sdk;

import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.jni.JniMcpClient;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Factory for official-SDK-backed MCP clients.
 *
 * <p>Mirrors agent-core-java's {@code OfficialMcpClientFactory}. On the rust
 * backend, {@link #create} returns a {@link JniMcpClient} - a thin JNI wrapper
 * around the Rust {@code StdioMcpClient} (rmcp-based stdio transport). The
 * Rust side spawns the npx/uvx/binary subprocess and owns the rmcp session;
 * Java holds only a {@code long} handle.
 *
 * <p>Transport support: stdio is implemented in Rust (rmcp). SSE /
 * streamable_http are not yet implemented on the Rust side - for those
 * client types the factory still returns the (no-op) {@link StubMcpClient}
 * so the agent doesn't crash; they will be filled in when rmcp's SSE
 * transport is wired up.
 */
public final class OfficialMcpClientFactory {

    private static final Logger log = LoggerFactory.getLogger(OfficialMcpClientFactory.class);

    private OfficialMcpClientFactory() {
    }

    /**
     * Create an MCP client for the given server config.
     *
     * <p>On the rust backend, both supported transports route through
     * {@link JniMcpClient}: the Rust {@code build_client} dispatches on
     * {@code client_type} - {@code StdioMcpClient} (rmcp TokioChildProcess) for
     * stdio, {@code StreamableHttpMcpClient} (rmcp 1.7
     * {@code StreamableHttpClientTransport::from_uri}, reads {@code params.url})
     * for streamable_http. Java holds only a {@code long} handle.
     *
     * @param config server config (clientType = "stdio" / "streamable_http", params, ...)
     * @return a {@link JniMcpClient} for stdio + streamable_http; a
     *         {@link StubMcpClient} for any other (unsupported) client type
     */
    public static McpClient create(McpServerConfig config) {
        String clientType = config != null ? config.getClientType() : "stdio";
        String serverName = config != null ? config.getServerName() : "null";
        if ("stdio".equals(clientType) || "streamable_http".equals(clientType)) {
            log.debug("OfficialMcpClientFactory.create: {} via Rust rmcp - server='{}'",
                    clientType, serverName);
            return new JniMcpClient(config);
        }
        // Unknown transport (e.g. legacy "sse") - not implemented on rust backend.
        log.warn("OfficialMcpClientFactory.create: clientType='{}' not supported on rust backend - "
                + "server='{}' returns StubMcpClient (no tools).", clientType, serverName);
        return new StubMcpClient(config);
    }

    /** Stub MCP client - all operations are no-ops / empty. */
    static class StubMcpClient implements McpClient {
        private final McpServerConfig config;

        StubMcpClient(McpServerConfig config) {
            this.config = config;
        }

        @Override
        public boolean connect(int retryTimes, float timeout) {
            log.debug("StubMcpClient.connect: server='{}' - no-op (stub)",
                    config != null ? config.getServerName() : "null");
            return true;
        }

        @Override
        public boolean disconnect(float timeout) {
            return true;
        }

        @Override
        public List<Object> listTools(float timeout) {
            return Collections.emptyList();
        }

        @Override
        public Object callTool(String toolName, Map<String, Object> arguments, float timeout) {
            throw new UnsupportedOperationException(
                    "MCP callTool not supported on rust backend (stub) - tool: " + toolName);
        }

        @Override
        public Optional<Object> getToolInfo(String toolName, float timeout) {
            return Optional.empty();
        }

        @Override
        public String getServerPath() {
            return config != null ? config.getServerPath() : "";
        }
    }
}
