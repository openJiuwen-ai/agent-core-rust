/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner.resourcemanager;

import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.runner.base.Ok;
import com.openjiuwen.core.runner.base.Result;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.sysop.SysOperation;
import com.openjiuwen.core.sysop.SysOperationCard;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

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
