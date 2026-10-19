/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner.resourcemanager;

/**
 * Manager for Tool instances, MCP servers, and SysOperation-related tools.
 * <p>
 * Thin-delegator skeleton: only the pure-string helpers consumed by the
 * cockpit extension are ported verbatim ({@link #generateMcpToolId}). The
 * MCP-server lifecycle (addToolServer / refresh / getMcpTools) sinks to Rust
 * in Phase 3d.
 */
public class ToolMgr {

    private ToolMgr() {
    }

    /**
     * Build the canonical MCP tool id.
     * <p>Verbatim port of agent-core-java's {@code generateMcpToolId}.
     *
     * @param serverId   the MCP server id
     * @param serverName the MCP server name
     * @param toolName   the tool name
     * @return {@code "serverId.serverName.toolName"}
     */
    public static String generateMcpToolId(String serverId, String serverName, String toolName) {
        return serverId + "." + serverName + "." + toolName;
    }
}
