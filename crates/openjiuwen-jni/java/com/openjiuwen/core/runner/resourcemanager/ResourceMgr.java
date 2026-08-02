/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner.resourcemanager;

import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpClientFactory;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.McpTool;
import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;
import com.openjiuwen.core.runner.base.Error;
import com.openjiuwen.core.runner.base.Ok;
import com.openjiuwen.core.runner.base.Result;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.sysop.SysOperation;
import com.openjiuwen.core.sysop.SysOperationCard;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Function;
import java.util.function.Supplier;

/**
 * Resource Manager facade for Tool registry.
 * <p>
 * Simplified version of agent-core-java's {@code ResourceMgr} — only
 * the tool management features that jiuwen_sa_java uses.
 */
public class ResourceMgr {

    private final ConcurrentHashMap<String, Tool> toolRegistry = new ConcurrentHashMap<>();
    private final ConcurrentHashMap<String, Tool> toolRegistryWithTag = new ConcurrentHashMap<>();
    /** SysOperation instances keyed by their card id. */
    private final ConcurrentHashMap<String, SysOperation> sysOpRegistry = new ConcurrentHashMap<>();
    /** Agent factories keyed by agent card id (Java-side holding tank). */
    private final ConcurrentHashMap<String, AgentEntry> agentRegistry = new ConcurrentHashMap<>();

    /** MCP server registrations keyed by serverId, holding the live client and discovered tools. */
    private final ConcurrentHashMap<String, McpServerResource> mcpServerResources = new ConcurrentHashMap<>();

    /**
     * Wrapper applied to every MCP client before it's bound into an {@link McpTool}.
     * <p>
     * Default is identity. A host extension layer (e.g. cockpit) that needs the
     * client to also implement task-RPC capabilities sets this to a wrapper that
     * returns an adapter backed by the underlying {@link McpClient} (so task RPC
     * is routed through the Rust rmcp kernel via {@code sendCustomRequest}).
     * <p>
     * Core keeps this injection point as a plain {@code Function&lt;McpClient, McpClient&gt;}
     * (both type params are core types) so core stays free of any extension
     * types. A host that has no extension layer leaves this as identity and MCP
     * tools call {@code McpClient.callTool} directly.
     */
    public static volatile Function<McpClient, McpClient> MCP_TOOL_WRAPPER = Function.identity();

    /** A registered MCP server: its config, live client, and the tools discovered from it. */
    private static final class McpServerResource {
        final McpServerConfig config;
        final McpClient client;
        final List<Tool> tools;

        McpServerResource(McpServerConfig config, McpClient client, List<Tool> tools) {
            this.config = config;
            this.client = client;
            this.tools = tools;
        }
    }

    /** A registered agent: its card, lazy supplier, owner tag, and cached instance. */
    private static final class AgentEntry {
        final AgentCard card;
        final Supplier<Object> supplier;
        final Object tag;
        final java.util.concurrent.atomic.AtomicReference<Object> instance =
                new java.util.concurrent.atomic.AtomicReference<>();

        AgentEntry(AgentCard card, Supplier<Object> supplier, Object tag) {
            this.card = card;
            this.supplier = supplier;
            this.tag = tag;
        }
    }

    /**
     * Add a tool instance with an optional owner tag.
     *
     * @param tool the tool instance to register
     * @param tag  optional owner tag (e.g. agent card id)
     */
    public void addTool(Tool tool, String tag) {
        String toolId = tool.getCard().getId();
        toolRegistry.put(toolId, tool);
        if (tag != null && !tag.isEmpty()) {
            toolRegistryWithTag.put(tag + ":" + toolId, tool);
        }
        // Also register by name for name-based lookup
        toolRegistry.put(tool.getCard().getName(), tool);
        sinkToolInstanceToRust(tool, tag);
    }

    // ========== 2c-β-6 tool dispatch bridge (java instance -> rust Runner::global) ==========

    /**
     * 2c-β-6 tool dispatch bridge: forward the registered tool instance to the
     * Rust {@code Runner::global()} resource manager (wrapped as a JNI
     * callback tool) so the Rust duplex {@code ReactLoop}'s
     * {@code get_tool_from_resource_mgr} — which reads the Rust global
     * registry, not this Java one — can resolve and really execute it.
     * Mirrors singleagent {@code ReActAgent.registerTool}'s sink, but keyed
     * process-globally (the duplex dispatch is not per-agent). A sink failure
     * (native lib absent, agent-free JVM) must never break the Java-side add —
     * swallow and warn, mirroring the {@code registerCallback} contract.
     */
    private void sinkToolInstanceToRust(Tool tool, String tag) {
        try {
            com.openjiuwen.jni.JniRunner.nativeAddCallbackTool(
                    toJniCallback(tool), toolCardJson(tool), tag == null ? "" : tag);
        } catch (Throwable t) {
            com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                    "addTool (rust dispatch bridge) failed for tool "
                            + tool.getCard().getName() + ": " + t);
        }
    }

    /**
     * Wrap any {@link Tool}'s {@code invoke(Map, Map)} as a JNI callback so
     * the Rust loop can execute it when the LLM calls the tool. Mirrors
     * singleagent {@code ReActAgent.toJniCallback}: {@code LocalFunction}
     * keeps the fast path (call the wrapped func directly); all other
     * subclasses go through {@code tool.invoke(inputs, Map.of())}. The result
     * is serialized to JSON; a tool exception surfaces as
     * {@code {"error": msg}} so the Rust side feeds it back as the tool result.
     */
    private static com.openjiuwen.jni.JniToolCallback toJniCallback(Tool tool) {
        if (tool instanceof com.openjiuwen.core.foundation.tool.function.LocalFunction localFunc) {
            return inputsJson -> {
                try {
                    @SuppressWarnings("unchecked")
                    Map<String, Object> inputs = SINK_GSON.fromJson(inputsJson, Map.class);
                    Object result = localFunc.getFunc().apply(inputs);
                    return toolResultToJson(result);
                } catch (Exception e) {
                    return SINK_GSON.toJson(Map.of("error",
                            e.getMessage() != null ? e.getMessage() : e.toString()));
                }
            };
        }
        return inputsJson -> {
            try {
                @SuppressWarnings("unchecked")
                Map<String, Object> inputs = SINK_GSON.fromJson(inputsJson, Map.class);
                Object result = tool.invoke(inputs, Map.of());
                return toolResultToJson(result);
            } catch (Exception e) {
                return SINK_GSON.toJson(Map.of("error",
                        e.getMessage() != null ? e.getMessage() : e.toString()));
            }
        };
    }

    /** Gson for the dispatch bridge's callback/card (de)serialization. */
    private static final com.google.gson.Gson SINK_GSON =
            new com.google.gson.GsonBuilder().disableHtmlEscaping().create();

    /** Build the JSON card descriptor the Rust {@code nativeAddCallbackTool} expects. */
    private static String toolCardJson(Tool tool) {
        ToolCard card = tool.getCard();
        return SINK_GSON.toJson(Map.of(
                "id", card.getId() != null ? card.getId() : "",
                "name", card.getName() != null ? card.getName() : "",
                "description", card.getDescription() != null ? card.getDescription() : "",
                "input_params", card.getInputParams() != null ? card.getInputParams() : Map.of()
        ));
    }

    /**
     * Serialize a tool result to JSON (mirrors singleagent
     * {@code ReActAgent.resultToJson}): Maps pass through (so
     * {@code {"output":..}} / {@code {"error":..}} shapes survive), other
     * POJOs are serialized field-by-field.
     */
    private static String toolResultToJson(Object result) {
        if (result == null) {
            return "{}";
        }
        return SINK_GSON.toJson(result);
    }

    /**
     * Get a tool instance by its id (without tag).
     *
     * @param toolId tool id or name
     * @return the tool instance, or null if not found
     */
    public Tool getTool(String toolId) {
        return toolRegistry.get(toolId);
    }

    /**
     * Get a tool instance by its id with tag.
     *
     * @param toolId tool id or name
     * @param tag    owner tag
     * @return the tool instance, or null if not found
     */
    public Tool getTool(String toolId, String tag) {
        // Try tag-specific lookup first, then fall back to generic
        Tool tool = toolRegistryWithTag.get(tag + ":" + toolId);
        if (tool != null) return tool;
        return toolRegistry.get(toolId);
    }

    /**
     * Tag-match strategy placeholder (compatibility with agent-core-java).
     * For agent-core-rust, we simplify to direct lookup.
     */
    public Tool getTool(String toolId, String tag, Object tagMatchStrategy) {
        return getTool(toolId, tag);
    }

    /**
     * List all registered tool instances (deduplicated by identity).
     * Used by agent-core-rust ReActAgent to push tools to the JNI Rust side
     * before invoke/stream.
     */
    public java.util.List<Tool> listTools() {
        // toolRegistry keys include both ids and names pointing to the same Tool;
        // dedupe by identity.
        java.util.List<Tool> result = new java.util.ArrayList<>();
        java.util.Set<Tool> seen = java.util.Collections.newSetFromMap(new java.util.IdentityHashMap<>());
        for (Tool t : toolRegistry.values()) {
            if (t != null && seen.add(t)) {
                result.add(t);
            }
        }
        return result;
    }

    // ========== Agent lookup ==========

    /**
     * Resolve a registered agent instance by id. The supplier registered via
     * {@link #addAgent} is invoked once (lazily) and the instance is cached.
     *
     * @param agentId the agent card id
     * @return the agent instance, or {@code null} if not found
     */
    public Object getAgent(String agentId) {
        AgentEntry entry = agentId == null ? null : agentRegistry.get(agentId);
        return entry == null ? null : entry.instance.updateAndGet(v -> v != null ? v : entry.supplier.get());
    }

    /**
     * Resolve a registered agent instance by id with tag + strategy (tag/strategy
     * ignored - direct id lookup, matching the simplified agent-core-rust model).
     */
    public Object getAgent(String agentId, Object tag, TagMatchStrategy tagMatchStrategy) {
        return getAgent(agentId);
    }

    // ========== Agent registration ==========

    /**
     * Register an agent card with a lazy supplier. The supplier builds the agent
     * instance on first {@link #getAgent}; the instance is then cached.
     *
     * @param card  the agent card
     * @param agent supplier that builds the agent instance
     * @param tag   optional owner tag
     * @return {@code Ok(card)} on success
     */
    public Result<AgentCard> addAgent(AgentCard card,
                                      Supplier<Object> agent,
                                      Object tag) {
        if (card == null) {
            return new com.openjiuwen.core.runner.base.Error<>(new RuntimeException("AgentCard must not be null"));
        }
        agentRegistry.put(card.getId(), new AgentEntry(card, agent, tag));
        return new Ok<>(card);
    }

    /**
     * Remove a registered agent by id. Returns the cached instance (or null).
     */
    public Object removeAgent(Object agentId, Object tag,
                              TagMatchStrategy tagMatchStrategy,
                              boolean shouldSkipMissingTag) {
        if (agentId == null) {
            return null;
        }
        AgentEntry entry = agentRegistry.remove(String.valueOf(agentId));
        return entry == null ? null : entry.instance.get();
    }

    // ========== MCP tool lookup ==========

    /**
     * Resolve MCP tools by name / server.
     * <p>Mirrors agent-core-java's {@code getMcpTool}; the Rust-backed MCP
     * tool registry is wired in Phase 3d.
     *
     * @param name               tool name (or list of names)
     * @param serverId           MCP server id
     * @param serverName         MCP server name
     * @param tag                owner tag
     * @param tagMatchStrategy   tag match strategy
     * @param shouldSkipMissingTag whether to skip missing-tag servers
     * @return a list of resolved {@link Tool}s
     */
    public Object getMcpTool(Object name, Object serverId, Object serverName,
                             Object tag, TagMatchStrategy tagMatchStrategy,
                             boolean shouldSkipMissingTag) {
        String sid = serverId == null ? "" : String.valueOf(serverId);
        String sname = serverName == null ? "" : String.valueOf(serverName);

        // Normalize the requested names (null/empty = all tools of the server).
        List<String> requestedNames = new ArrayList<>();
        if (name instanceof List<?> list) {
            for (Object n : list) {
                if (n != null) requestedNames.add(String.valueOf(n));
            }
        } else if (name != null) {
            requestedNames.add(String.valueOf(name));
        }

        List<Tool> resolved = new ArrayList<>();
        McpServerResource res = mcpServerResources.get(sid);
        if (res != null) {
            // Server is registered locally: return its tools (filtered by name).
            for (Tool tool : res.tools) {
                String toolName = tool.getCard() != null ? tool.getCard().getName() : null;
                if (requestedNames.isEmpty() || (toolName != null && requestedNames.contains(toolName))) {
                    resolved.add(tool);
                }
            }
        } else if (!requestedNames.isEmpty()) {
            // Fallback: synthesize composite ids and look them up in the tool registry.
            for (String toolName : requestedNames) {
                String toolId = ToolMgr.generateMcpToolId(sid, sname, toolName);
                Tool tool = toolRegistry.get(toolId);
                if (tool != null) resolved.add(tool);
            }
        }
        return resolved;
    }

    // ========== Tool / MCP-server lifecycle ==========

    /**
     * Remove a registered tool by id.
     * <p>Mirrors agent-core-java's {@code removeTool}; the Rust-backed resource
     * registry is wired in Phase 3d.
     */
    public Object removeTool(Object toolId, Object tag,
                              TagMatchStrategy tagMatchStrategy,
                              boolean shouldSkipMissingTag) {
        if (toolId == null) {
            return null;
        }
        String id = String.valueOf(toolId);
        Tool removed = toolRegistry.remove(id);
        toolRegistryWithTag.values().removeIf(t -> t == removed);
        return removed;
    }

    /**
     * Add an MCP server and discover its tools.
     * <p>Mirrors agent-core-java's {@code addMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> addMcpServer(Object serverConfig, Object tag, Double expiryTime) throws Exception {
        if (!(serverConfig instanceof McpServerConfig config)) {
            return List.of(new Error<>(new IllegalArgumentException(
                    "addMcpServer expects McpServerConfig, got: "
                            + (serverConfig == null ? "null" : serverConfig.getClass().getName()))));
        }
        String serverId = config.getServerId() != null ? config.getServerId() : config.getServerName();
        String serverName = config.getServerName() != null ? config.getServerName() : serverId;
        String tagStr = tag == null ? null : String.valueOf(tag);

        // Idempotent: if already registered, return Ok without re-connecting.
        if (serverId != null && mcpServerResources.containsKey(serverId)) {
            return List.of(new Ok<>(serverId));
        }

        McpClient client;
        try {
            // Rust path: OfficialMcpClientFactory returns a JniMcpClient (rmcp-backed)
            // for streamable_http / stdio. This is the "core sinks to Rust" path.
            client = com.openjiuwen.core.foundation.tool.mcp.sdk.OfficialMcpClientFactory.create(config);
            if (!client.connect()) {
                return List.of(new Error<>(new RuntimeException(
                        "MCP server connect returned false: " + serverName + " @ " + config.getServerPath())));
            }
        } catch (Exception e) {
            return List.of(new Error<>(e));
        }

        List<Object> rawCards;
        try {
            rawCards = client.listTools();
        } catch (Exception e) {
            try { client.disconnect(); } catch (Exception ignored) { }
            return List.of(new Error<>(e));
        }

        List<Tool> tools = new ArrayList<>();
        for (Object raw : rawCards) {
            McpToolCard card = toMcpToolCard(raw);
            if (card == null || card.getName() == null || card.getName().isBlank()) {
                continue;
            }
            String compositeId = ToolMgr.generateMcpToolId(serverId, serverName, card.getName());
            card.setId(compositeId);
            card.setServerId(serverId);
            card.setServerName(serverName);
            // Apply the host extension wrapper (default identity) so an extension
            // layer can surface capabilities (task RPC) without core depending
            // on extension types.
            McpTool tool = new McpTool(MCP_TOOL_WRAPPER.apply(client), card);
            addTool(tool, tagStr);
            tools.add(tool);
        }

        if (serverId != null) {
            mcpServerResources.put(serverId, new McpServerResource(config, client, tools));
        }
        return List.of(new Ok<>(serverId));
    }

    /** Coerce a {@code listTools()} entry into a {@link McpToolCard}, copying fields. */
    private static McpToolCard toMcpToolCard(Object raw) {
        if (raw instanceof McpToolCard card) {
            return card;
        }
        if (raw == null) {
            return null;
        }
        // Fallback: deserialize generic maps via JSON (JNI listTools already returns
        // McpToolCard instances, but be defensive against other client impls).
        try {
            return new com.fasterxml.jackson.databind.ObjectMapper()
                    .convertValue(raw, McpToolCard.class);
        } catch (Exception ignored) {
            return null;
        }
    }

    /**
     * Remove MCP servers by id/name.
     * <p>Mirrors agent-core-java's {@code removeMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> removeMcpServer(Object serverId, Object serverName,
                                                 Object tag, TagMatchStrategy tagMatchStrategy,
                                                 boolean shouldSkipMissingTag) throws Exception {
        String sid = serverId == null ? "" : String.valueOf(serverId);
        String sname = serverName == null ? "" : String.valueOf(serverName);
        List<Result<String>> results = new ArrayList<>();
        String tagStr = tag == null ? null : String.valueOf(tag);

        // If we have a serverId match, remove that server's tools + disconnect.
        McpServerResource res = sid.isEmpty() ? null : mcpServerResources.remove(sid);
        if (res == null && !sname.isEmpty()) {
            // Fallback: match by serverName.
            for (var entry : mcpServerResources.entrySet()) {
                if (sname.equals(entry.getValue().config.getServerName())) {
                    res = mcpServerResources.remove(entry.getKey());
                    break;
                }
            }
        }
        if (res == null) {
            if (shouldSkipMissingTag) {
                results.add(new Ok<>(sid));
                return results;
            }
            results.add(new Error<>(new RuntimeException(
                    "MCP server not registered: id=" + sid + " name=" + sname)));
            return results;
        }
        for (Tool tool : res.tools) {
            if (tool.getCard() != null && tool.getCard().getId() != null) {
                removeTool(tool.getCard().getId(), tag, tagMatchStrategy, shouldSkipMissingTag);
            }
        }
        try {
            res.client.disconnect();
        } catch (Exception ignored) { }
        results.add(new Ok<>(sid));
        return results;
    }

    /**
     * Refresh an MCP server's tool list.
     * <p>Mirrors agent-core-java's {@code refreshMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> refreshMcpServer(Object serverId, Object serverName,
                                                  Object tag, TagMatchStrategy tagMatchStrategy,
                                                  boolean shouldIgnoreException,
                                                  boolean shouldSkipMissingTag) {
        // For the demo path, tool lists are static within a session; a full
        // re-disconnect/re-list can be added if a server advertises
        // listChanged. Returning an empty list mirrors the original's
        // no-op-on-no-change behavior and avoids tearing down a live session.
        return Collections.emptyList();
    }

    /**
     * Add a sys-operation: build the {@link SysOperation} instance from the
     * card (which creates the Rust runtime + JNI handle), store it keyed by
     * {@code card.getId()}.
     *
     * <p>Unlike agent-core-java, we do NOT auto-register each fs/shell/code
     * method as a {@code LocalFunction} Tool here — jiuwen_sa_java's
     * {@code SkillRegistrar} surfaces those methods' cards separately via
     * {@link #getSysOpToolCards} and uses the harness tools (CodeTool/
     * ReadFileTool/SkillTool) for actual execution. So the auto-registered
     * tool instances would never be invoked; we skip them.
     *
     * @param card the sys-operation card
     * @param tag  optional owner tag (ignored — sys-ops are global)
     * @return {@code Ok(card)} on success, {@code Error} on failure
     */
    public Result<SysOperationCard> addSysOperation(SysOperationCard card, Object tag) {
        if (card == null) {
            return new com.openjiuwen.core.runner.base.Error<>(new RuntimeException("SysOperationCard must not be null"));
        }
        try {
            SysOperation instance = new SysOperation(card);
            sysOpRegistry.put(card.getId(), instance);
            return new com.openjiuwen.core.runner.base.Ok<>(card);
        } catch (Exception e) {
            return new com.openjiuwen.core.runner.base.Error<>(new RuntimeException("addSysOperation failed: " + e.getMessage()));
        }
    }

    /**
     * Get a sys-operation instance by id.
     *
     * <p>Returns a single {@link SysOperation} when the id is a String (the
     * common case); agent-core-java may return a {@code List<SysOperation>},
     * and {@code SkillRegistrar} handles both — so callers should
     * {@code instanceof} check. We always return the single instance here.
     *
     * @param id              the sys-operation card id
     * @param tag             optional owner tag (ignored)
     * @param tagMatchStrategy ignored (compatibility)
     * @return the {@link SysOperation}, or {@code null} if not found
     */
    public Object getSysOperation(String id, Object tag, Object tagMatchStrategy) {
        if (id == null) return null;
        return sysOpRegistry.get(id);
    }

    /**
     * Build + return a {@link ToolCard} for a sys-operation method (the card
     * the LLM sees). The card id follows agent-core-java's
     * {@code "{cardId}.{opType}.{methodName}"} convention; the name is the
     * camelCase method name (e.g. {@code readFile}) so ReActAgent's
     * warnMissingSkillReadFileTool finds it.
     *
     * @param sysOperationId the sys-operation card id
     * @param operationName  the op group ("fs" / "code" / "shell")
     * @param toolName       the method name (camelCase, e.g. "readFile")
     * @return a {@link ToolCard}, or {@code null} if the sys-op isn't found
     */
    public Object getSysOpToolCards(String sysOperationId, Object operationName, Object toolName) {
        if (sysOperationId == null || !sysOpRegistry.containsKey(sysOperationId)) {
            return null;
        }
        String opName = String.valueOf(operationName);
        String methodName = String.valueOf(toolName);
        String id = SysOperationCard.generateToolId(sysOperationId, opName, methodName);
        ToolCard card = new ToolCard();
        // BaseCard fields
        card.setId(id);
        card.setName(methodName);
        card.setDescription("sysop " + opName + "." + methodName);
        // A minimal input schema per method (the harness tools inject their
        // own schemas on their cards; this is the sys-op's own card surfaced
        // via addSysOpToolCard in SkillRegistrar — give it a basic schema).
        Map<String, Object> schema = basicSchemaFor(opName, methodName);
        card.setInputParams(schema);
        return card;
    }

    /** Minimal JSON-schema for a sys-op method card. */
    private static Map<String, Object> basicSchemaFor(String opName, String methodName) {
        Map<String, Object> props = new HashMap<>();
        switch (methodName) {
            case "readFile", "writeFile", "listFiles", "searchFiles" -> {
                Map<String, Object> path = new HashMap<>();
                path.put("type", "string");
                props.put("path", path);
                if (methodName.equals("writeFile")) {
                    Map<String, Object> content = new HashMap<>();
                    content.put("type", "string");
                    props.put("content", content);
                }
                if (methodName.equals("searchFiles")) {
                    Map<String, Object> pattern = new HashMap<>();
                    pattern.put("type", "string");
                    props.put("pattern", pattern);
                }
            }
            default -> {
            }
        }
        Map<String, Object> schema = new HashMap<>();
        schema.put("type", "object");
        schema.put("properties", props);
        return schema;
    }
}
