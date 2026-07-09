/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.foundation.tool.mcp;

import com.openjiuwen.core.foundation.tool.Tool;

import java.util.Iterator;
import java.util.Map;

/**
 * MCP Tool — wraps an MCP server tool for LLM function calling.
 *
 * <p>Slim version of agent-core-java's {@code McpTool}. {@code invoke}
 * delegates to {@link McpClient#callTool(String, Map)}. <b>Note</b>: on the
 * rust backend this tool is never instantiated in practice —
 * {@code OfficialMcpClientFactory.create} returns a stub whose
 * {@code listTools()} is empty, so {@code McpToolRegistrar} registers 0 MCP
 * tools. The class is here for API compatibility (and for when the real
 * Rust MCP client lands).
 */
public class McpTool extends Tool {

    private final McpClient mcpClient;

    /**
     * Create an MCP tool.
     *
     * @param mcpClient the MCP client instance
     * @param card      the MCP tool card
     */
    public McpTool(McpClient mcpClient, McpToolCard card) {
        super(card);
        if (mcpClient == null) {
            throw new IllegalArgumentException("mcpClient must not be null for card: " + card);
        }
        this.mcpClient = mcpClient;
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        Map<String, Object> arguments = inputs != null ? inputs : Map.of();
        Object result = mcpClient.callTool(card.getName(), arguments);
        return Map.of("result", result);
    }

    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        throw new UnsupportedOperationException("MCP streaming not supported (card: " + card.getName() + ")");
    }
}
