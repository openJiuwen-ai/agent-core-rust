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
 * delegates to {@link McpClient#callTool(String, Map)}. On the rust backend
 * {@code OfficialMcpClientFactory.create} returns a real {@code JniMcpClient}
 * backed by the rmcp kernel, so {@code listTools()} surfaces the server's
 * tools and {@code McpToolRegistrar} registers them for LLM function calling.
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

    /** Underlying MCP transport client (shared per server). */
    public McpClient getMcpClient() {
        return mcpClient;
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
