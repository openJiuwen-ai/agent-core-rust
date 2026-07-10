/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner.resourcemanager;

import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.runner.base.Ok;
import com.openjiuwen.core.runner.base.Result;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.sysop.SysOperation;
import com.openjiuwen.core.sysop.SysOperationCard;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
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
        throw new UnsupportedOperationException("ResourceMgr.getMcpTool not wired until Phase 3d");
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
        throw new UnsupportedOperationException("ResourceMgr.removeTool not wired until Phase 3d");
    }

    /**
     * Add an MCP server and discover its tools.
     * <p>Mirrors agent-core-java's {@code addMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> addMcpServer(Object serverConfig, Object tag, Double expiryTime) throws Exception {
        throw new UnsupportedOperationException("ResourceMgr.addMcpServer not wired until Phase 3d");
    }

    /**
     * Remove MCP servers by id/name.
     * <p>Mirrors agent-core-java's {@code removeMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> removeMcpServer(Object serverId, Object serverName,
                                                 Object tag, TagMatchStrategy tagMatchStrategy,
                                                 boolean shouldSkipMissingTag) throws Exception {
        throw new UnsupportedOperationException("ResourceMgr.removeMcpServer not wired until Phase 3d");
    }

    /**
     * Refresh an MCP server's tool list.
     * <p>Mirrors agent-core-java's {@code refreshMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> refreshMcpServer(Object serverId, Object serverName,
                                                  Object tag, TagMatchStrategy tagMatchStrategy,
                                                  boolean shouldIgnoreException,
                                                  boolean shouldSkipMissingTag) {
        throw new UnsupportedOperationException("ResourceMgr.refreshMcpServer not wired until Phase 3d");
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
