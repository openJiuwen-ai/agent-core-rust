/*
 * agent-core-rust - API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.SessionContextHolder;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.workflow.WorkflowCard;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Agent Ability Manager.
 * <p>
 * Mirrors agent-core-java's {@code AbilityManager}.
 * Stores available ability Cards for Agent (metadata only, no instances).
 */
public class AbilityManager {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final ConcurrentHashMap<String, ToolCard> tools = new ConcurrentHashMap<>();
    // ANDROID_PROFILE_BEGIN:workflow
    private final ConcurrentHashMap<String, WorkflowCard> workflows = new ConcurrentHashMap<>();
    // ANDROID_PROFILE_END
    private final ConcurrentHashMap<String, AgentCard> agents = new ConcurrentHashMap<>();
    // ANDROID_PROFILE_BEGIN:cockipt_device
    private final ConcurrentHashMap<String, McpServerConfig> mcpServers = new ConcurrentHashMap<>();
    // ANDROID_PROFILE_END

    /**
     * Add an ability card.
     *
     * @param ability the ability card to add (ToolCard, WorkflowCard, AgentCard, or McpServerConfig;
     *               a {@link List} of these is also accepted)
     * @return whether a new ability name was added
     */
    public AddAbilityResult add(Object ability) {
        if (ability instanceof List<?> list) {
            boolean any = false;
            for (Object item : list) {
                any = addSingle(item) || any;
            }
            return new AddAbilityResult(any);
        }
        return new AddAbilityResult(addSingle(ability));
    }

    private boolean addSingle(Object ability) {
        if (ability instanceof ToolCard toolCard) {
            String key = (toolCard.getName() == null || toolCard.getName().isBlank())
                    ? toolCard.getId() : toolCard.getName();
            boolean added = !tools.containsKey(key);
            tools.put(key, toolCard);
            return added;
        }
        // ANDROID_PROFILE_BEGIN:workflow
        else if (ability instanceof WorkflowCard wfCard) {
            String key = (wfCard.getName() == null || wfCard.getName().isBlank())
                    ? wfCard.getId() : wfCard.getName();
            boolean added = !workflows.containsKey(key);
            workflows.put(key, wfCard);
            return added;
        }
        // ANDROID_PROFILE_END
        else if (ability instanceof AgentCard agentCard) {
            String key = (agentCard.getName() == null || agentCard.getName().isBlank())
                    ? agentCard.getId() : agentCard.getName();
            boolean added = !agents.containsKey(key);
            agents.put(key, agentCard);
            sinkAgentAbilityToRust(agentCard);
            return added;
        }
        // ANDROID_PROFILE_BEGIN:cockipt_device
        else if (ability instanceof McpServerConfig mcpConfig) {
            String key = mcpConfig.getServerName();
            boolean added = !mcpServers.containsKey(key);
            mcpServers.put(key, mcpConfig);
            return added;
        }
        // ANDROID_PROFILE_END

        Loggers.AGENT.warning("Unknown ability type: "
                + (ability != null ? ability.getClass().getName() : "null"));
        return false;
    }

    /**
     * Phase-3 (core-rust-sink): bridge an {@link AgentCard} ability into an
     * executable tool so the Rust loop can really invoke it. The Rust ability
     * dispatch resolves every call as a <b>tool</b> in {@code Runner::global()}
     * (the workflow/agent/mcp dispatch branches are deferred), so wrap this
     * class's own agent-branch invocation ({@code executeSingleToolCall}'s
     * {@code agents} arm: {@code getAgent} + {@code Runner.runAgent} with a
     * per-call child session) as a {@code LocalFunction} and register it via
     * {@code Runner.resourceMgr().addTool} — which double-writes the instance
     * into the Rust {@code Runner::global()} through the 2c-β-6 dispatch
     * bridge. Subclasses (e.g. the demo {@code SystemAgentAbilityManager})
     * inherit the sink; the Java-side agent dispatch is untouched (the
     * wrapper lives in the resource manager, not in {@code tools}). A
     * native-side failure only warns, mirroring the {@code registerCallback}
     * swallow contract.
     */
    private void sinkAgentAbilityToRust(AgentCard agentCard) {
        String agentId = (agentCard.getId() == null || agentCard.getId().isBlank())
                ? agentCard.getName() : agentCard.getId();
        String name = (agentCard.getName() == null || agentCard.getName().isBlank())
                ? agentId : agentCard.getName();
        ToolCard card = ToolCard.builder()
                .id("agent_ability_" + agentId)
                .name(name)
                .description(agentCard.getDescription() != null ? agentCard.getDescription() : "")
                .inputParams(java.util.Map.of())
                .build();
        com.openjiuwen.core.foundation.tool.Tool tool =
                new com.openjiuwen.core.foundation.tool.function.LocalFunction(card, inputs -> {
                    Object agentInstance = Runner.resourceMgr().getAgent(agentId);
                    if (agentInstance == null) {
                        throw new IllegalStateException(
                                "Agent instance not found in resource_mgr: " + agentId);
                    }
                    java.util.Map<String, Object> args = new java.util.LinkedHashMap<>(
                            inputs != null ? inputs : java.util.Map.of());
                    // DemoRemoteAgentArgsRail parity: native tool_calls often
                    // carry only `subtask` (cockpit XML align already mirrors
                    // it; OpenAI-style tool_calls do not).
                    Object query = args.get("query");
                    Object subtask = args.get("subtask");
                    if ((query == null || String.valueOf(query).isBlank())
                            && subtask != null && !String.valueOf(subtask).isBlank()) {
                        args.put("query", String.valueOf(subtask).trim());
                    }
                    // RemoteAgentDelegationRail parity: sticky A2A context_id
                    // per (hostSession, agent). Never mint a fresh UUID here —
                    // that breaks multi-turn navi (「第一个」) resume.
                    String conversationId = firstNonBlankArg(args.get("conversation_id"));
                    // ANDROID_PROFILE_BEGIN:l2
                    if (conversationId == null) {
                        Session host = SessionContextHolder.getCurrentSession();
                        if (host != null && host.getSessionId() != null
                                && !host.getSessionId().isBlank()) {
                            conversationId = com.openjiuwen.core.duplexagent.DuplexDelegationSession
                                    .childConversationId(host.getSessionId(), agentId);
                            com.openjiuwen.core.duplexagent.schema.PendingRemoteView pending =
                                    com.openjiuwen.core.duplexagent.DuplexDelegationSession
                                            .pending(host);
                            if (pending != null
                                    && agentId.equalsIgnoreCase(pending.remoteAgentId())
                                    && pending.childConversationId() != null
                                    && !pending.childConversationId().isBlank()) {
                                conversationId = pending.childConversationId();
                            }
                        }
                    }
                    // ANDROID_PROFILE_END
                    if (conversationId == null || conversationId.isBlank()) {
                        conversationId = agentId;
                    }
                    args.put("conversation_id", conversationId);
                    AgentSessionApi childSession =
                            AgentSessionApi.create(conversationId, null, agentCard);
                    // Prefer A2A streaming so mid-flight frames (display_style
                    // status/result — gray italic DA plan + bold tool body) reach
                    // the SA tool column while the rust React bridge is bound.
                    // The host tool_call_id stays in args: the rust
                    // client_stream strips it (never sent on the wire) and uses
                    // it to pin the exact barge slot, so rust is the single
                    // tool-column forwarder — no JVM onEvent round-trip.
                    // ANDROID_PROFILE_BEGIN:a2a_remote
                    if (agentInstance instanceof com.openjiuwen.core.runner.drunner.remoteclient
                            .A2aCapableRemoteAgent remote
                            && remote.isStreamingEnabled()) {
                        try {
                            String hostCallId = firstNonBlankArg(args.get("_ojw_host_tool_call_id"));
                            String agentName = name;
                            Loggers.AGENT.info(
                                    "[BARGE-ATTR] invokeStreaming start agent={} hostCallId={}",
                                    agentName,
                                    hostCallId);
                            Object result = remote.invokeStreaming(args, null);
                            if (result instanceof java.util.Map<?, ?> map) {
                                @SuppressWarnings("unchecked")
                                java.util.Map<String, Object> resultMap =
                                        (java.util.Map<String, Object>) map;
                                com.openjiuwen.jni.JniRemoteToolColumn.flushFinalOutput(
                                        resultMap, agentName, hostCallId);
                            }
                            Loggers.AGENT.info(
                                    "[BARGE-ATTR] invokeStreaming done agent={} hostCallId={}",
                                    agentName,
                                    hostCallId);
                            return result;
                        } catch (Exception e) {
                            throw new IllegalStateException(
                                    "A2A remote agent invokeStreaming failed (" + agentId + "): "
                                            + e.getMessage(),
                                    e);
                        }
                    }
                    // ANDROID_PROFILE_END
                    return Runner.runAgent(agentInstance, args, childSession, null);
                });
        try {
            Runner.resourceMgr().addTool(tool, "");
        } catch (Throwable t) {
            Loggers.AGENT.warning("add(AgentCard) rust bridge failed for agent " + agentId + ": " + t);
        }
    }

    /**
     * Remove an ability by name.
     *
     * @param name ability name
     * @return removed ability, or null if not found
     */
    public Object remove(String name) {
        Object removed = tools.remove(name);
        // ANDROID_PROFILE_BEGIN:workflow
        if (removed == null) removed = workflows.remove(name);
        // ANDROID_PROFILE_END
        if (removed == null) removed = agents.remove(name);
        // ANDROID_PROFILE_BEGIN:cockipt_device
        if (removed == null) removed = mcpServers.remove(name);
        // ANDROID_PROFILE_END
        return removed;
    }

    /**
     * Get an ability Card by name.
     *
     * @param name ability name
     * @return ability card, or null
     */
    public Object get(String name) {
        Object result = tools.get(name);
        if (result != null) return result;
        // ANDROID_PROFILE_BEGIN:workflow
        result = workflows.get(name);
        if (result != null) return result;
        // ANDROID_PROFILE_END
        result = agents.get(name);
        if (result != null) return result;
        // ANDROID_PROFILE_BEGIN:cockipt_device
        result = mcpServers.get(name);
        // ANDROID_PROFILE_END
        return result;
    }

    /**
     * List all ability Cards.
     */
    public List<Object> list() {
        List<Object> abilities = new ArrayList<>();
        abilities.addAll(tools.values());
        // ANDROID_PROFILE_BEGIN:workflow
        abilities.addAll(workflows.values());
        // ANDROID_PROFILE_END
        abilities.addAll(agents.values());
        // ANDROID_PROFILE_BEGIN:cockipt_device
        abilities.addAll(mcpServers.values());
        // ANDROID_PROFILE_END
        return abilities;
    }

    /**
     * Get ToolInfo list (for LLM usage).
     */
    public List<ToolInfo> listToolInfo() {
        return listToolInfo(null, null);
    }

    /**
     * Get ToolInfo list (for LLM usage) with optional name/server filtering.
     * <p>Mirrors agent-core-java's {@code listToolInfo} — surfaces MCP tools by
     * querying {@link com.openjiuwen.core.runner.Runner#resourceMgr()} and
     * caching their cards into the {@code tools} map.
     *
     * @param names          optional tool names to include
     * @param mcpServerName  optional MCP server name to include
     * @return list of ToolInfo objects
     */
    public List<ToolInfo> listToolInfo(List<String> names, String mcpServerName) {
        List<ToolInfo> toolInfos = new ArrayList<>();

        for (ToolCard toolCard : tools.values()) {
            if (names == null || names.contains(toolCard.getName())) {
                appendToolInfo(toolInfos, toolCard.toolInfo());
            }
        }

        // ANDROID_PROFILE_BEGIN:workflow
        for (WorkflowCard wfCard : workflows.values()) {
            if (names == null || names.contains(wfCard.getName())) {
                appendToolInfo(toolInfos, wfCard.toolInfo());
            }
        }

        // ANDROID_PROFILE_END
        for (AgentCard agentCard : agents.values()) {
            if (names == null || names.contains(agentCard.getName())) {
                // AgentCard.toolInfo() is declared to return Object (inherits BaseCard.toolInfo():Object)
                // - match agent-core-java's defensive instanceof check rather than a direct cast.
                appendToolInfo(toolInfos, agentCard.toolInfo());
            }
        }

        // ANDROID_PROFILE_BEGIN:cockipt_device
        for (McpServerConfig mcpServer : mcpServers.values()) {
            if (mcpServerName != null && !mcpServerName.equals(mcpServer.getServerName())) {
                continue;
            }
            appendMcpToolInfos(toolInfos, names, mcpServer);
        }

        // ANDROID_PROFILE_END
        return toolInfos;
    }

    // ANDROID_PROFILE_BEGIN:cockipt_device
    /** Surface MCP tools for one server: query ResourceMgr, cache each card. */
    private void appendMcpToolInfos(List<ToolInfo> toolInfos, List<String> names, McpServerConfig mcpServer) {
        try {
            Object mcpTools = Runner.resourceMgr().getMcpTool(
                    names,
                    mcpServer.getServerId(),
                    mcpServer.getServerName(),
                    null,
                    TagMatchStrategy.ALL,
                    true
            );
            if (mcpTools instanceof List<?> toolList) {
                for (Object toolObj : toolList) {
                    cacheMcpToolInfo(toolInfos, toolObj);
                }
            } else {
                cacheMcpToolInfo(toolInfos, mcpTools);
            }
        } catch (Exception e) {
            Loggers.AGENT.warning("Failed to list MCP tool infos for server " + mcpServer.getServerName()
                    + ": " + e.getMessage());
        }
    }

    /** Cache an MCP tool's card into the tools map and append its ToolInfo. */
    private void cacheMcpToolInfo(List<ToolInfo> toolInfos, Object toolObj) {
        if (!(toolObj instanceof Tool tool) || tool.getCard() == null) {
            return;
        }
        String toolName = tool.getCard().getName();
        tools.put(toolName, tool.getCard());
        appendToolInfo(toolInfos, tool.getCard().toolInfo());
    }

    // ANDROID_PROFILE_END
    /** Add a toolInfo object to the list only if it is actually a {@link ToolInfo}. */
    private static void appendToolInfo(List<ToolInfo> toolInfos, Object toolInfoObj) {
        if (toolInfoObj instanceof ToolInfo toolInfo) {
            toolInfos.add(toolInfo);
        }
    }

    /** Result returned by {@link #add(Object)}. */
    public record AddAbilityResult(boolean added) {}

    /**
     * Entry holding the result of a single tool execution (result + tool message).
     *
     * <p>Mirrors agent-core-java's {@code AbilityManager.ToolExecutionEntry}. The record
     * is the unit returned by {@link #execute} and {@link #executeSingleToolCall}; the
     * consuming subclass {@code CockpitAbilityManager} overrides both and constructs
     * entries directly.
     */
    public record ToolExecutionEntry(Object result, ToolMessage toolMessage) {
    }

    /**
     * Execute one or more tool calls within a rail callback context.
     *
     * <p>Phase 3c skeleton: the behavioral backing (parallel/sequential tool dispatch,
     * rail interception, interrupt handling) lives in Rust and lands in Phase 3d. Until
     * wired, this throws {@link UnsupportedOperationException}. The signature mirrors the
     * vendored original so {@code CockpitAbilityManager.execute} overrides and compiles
     * unchanged.
     */
    public List<ToolExecutionEntry> execute(
            AgentCallbackContext ctx,
            Object toolCall,
            Session session,
            String tag) {
        throw new UnsupportedOperationException("execute not wired until Phase 3d");
    }

    /**
     * Execute a single tool call.
     *
     * <p>Mirrors agent-core-java's {@code AbilityManager.executeSingleToolCall}: dispatches
     * by ability type &mdash; registered {@link ToolCard} via the resource manager, registered
     * {@link WorkflowCard} via {@code Runner.runWorkflow}, registered {@link AgentCard} as an
     * agent-to-agent call via {@code Runner.runAgent}, and MCP tools resolved from
     * {@code mcpServers}. The cockpit subclass {@code CockpitAbilityManager} overrides this
     * and only {@code super}-calls here for {@link WorkflowCard}/{@link AgentCard}/unknown
     * tools, so this is the core fallback dispatch.
     */
    public ToolExecutionEntry executeSingleToolCall(ToolCall toolCall, Session session, String tag) {
        String toolName = toolCall.getName();

        Map<String, Object> toolArgs = parseToolArgs(toolCall.getArguments());

        Object result;

        if (tools.containsKey(toolName)) {
            ToolCard toolCard = tools.get(toolName);
            String toolId = toolCard.getId() != null ? toolCard.getId() : toolCard.getName();
            Tool tool = getToolFromResourceMgr(toolId, tag);
            if (tool == null) {
                throw buildExecutionError(toolCall, "Tool instance not found in resource_mgr: " + toolId);
            }
            try {
                result = invokeTool(tool, toolArgs, session);
                logToolResult(result);
            } catch (Exception e) {
                String errorMsg = "Tool execution error: "
                        + (e instanceof BaseError be ? be.toString() : e.getMessage());
                Loggers.AGENT.error(errorMsg);
                Loggers.TOOL.info("Tool result: None");
                throw buildExecutionError(toolCall, errorMsg);
            }
        }
        // ANDROID_PROFILE_BEGIN:workflow
        else if (workflows.containsKey(toolName)) {
            WorkflowCard workflowCard = workflows.get(toolName);
            String workflowId = workflowCard.getId() != null ? workflowCard.getId() : workflowCard.getName();
            try {
                // The workflow must be registered in resourceMgr (Runner.runWorkflow
                // resolves the id there); a miss surfaces as a BaseError below.
                result = Runner.runWorkflow(workflowId, toolArgs, adaptSubtaskSession(session), null);
            } catch (Exception e) {
                String errorMsg = "Workflow execution error: "
                        + (e instanceof BaseError be ? be.toString() : e.getMessage());
                Loggers.AGENT.error(errorMsg);
                Loggers.TOOL.info("Tool result: None");
                throw buildExecutionError(toolCall, errorMsg);
            }
        }
        // ANDROID_PROFILE_END
        else if (agents.containsKey(toolName)) {
            AgentCard agentCard = agents.get(toolName);
            String agentId = agentCard.getId() != null ? agentCard.getId() : agentCard.getName();
            Object agentInstance = Runner.resourceMgr().getAgent(agentId);
            if (agentInstance == null) {
                throw buildExecutionError(toolCall, "Agent instance not found in resource_mgr: " + agentId);
            }
            try {
                String childSessionId = session != null
                        ? session.getSessionId() + ":" + toolCall.getId()
                        : "default_session:" + toolCall.getId();
                toolArgs.put("conversation_id", childSessionId);
                AgentSessionApi childSession = AgentSessionApi.create(childSessionId, null, agentCard);
                result = Runner.runAgent(agentInstance, toolArgs, childSession, null);
            } catch (Exception e) {
                String errorMsg = "Agent execution error: "
                        + (e instanceof BaseError be ? be.toString() : e.getMessage());
                Loggers.AGENT.error(errorMsg);
                Loggers.TOOL.info("Tool result: None");
                throw buildExecutionError(toolCall, errorMsg);
            }
        }
        // ANDROID_PROFILE_BEGIN:cockipt_device
        else if (!mcpServers.isEmpty()) {
            Tool tool = resolveMcpToolByName(toolName);
            if (tool != null) {
                try {
                    result = invokeTool(tool, toolArgs, session);
                    logToolResult(result);
                } catch (Exception e) {
                    String errorMsg = "Tool execution error: "
                            + (e instanceof BaseError be ? be.toString() : e.getMessage());
                    Loggers.AGENT.error(errorMsg);
                    Loggers.TOOL.info("Tool result: None");
                    throw buildExecutionError(toolCall, errorMsg);
                }
            } else if (mcpServers.containsKey(toolName)) {
                throw buildExecutionError(toolCall,
                        "MCP server name is not directly executable: " + toolName
                                + ". Call one of its tools instead.");
            } else {
                Tool fallbackTool = getToolFromResourceMgr(toolName, tag);
                if (fallbackTool == null) {
                    throw buildExecutionError(toolCall, "Ability not found in resource_mgr: " + toolName);
                }
                try {
                    result = invokeTool(fallbackTool, toolArgs, session);
                    logToolResult(result);
                } catch (Exception e) {
                    String errorMsg = "Tool execution error: "
                            + (e instanceof BaseError be ? be.toString() : e.getMessage());
                    Loggers.AGENT.error(errorMsg);
                    Loggers.TOOL.info("Tool result: None");
                    throw buildExecutionError(toolCall, errorMsg);
                }
            }
        } else if (mcpServers.containsKey(toolName)) {
            throw buildExecutionError(toolCall, "MCP tool execution not yet implemented: " + toolName);
        }
        // ANDROID_PROFILE_END
        else {
            Tool tool = getToolFromResourceMgr(toolName, tag);
            if (tool == null) {
                throw buildExecutionError(toolCall, "Ability not found in resource_mgr: " + toolName);
            }
            try {
                result = invokeTool(tool, toolArgs, session);
                logToolResult(result);
            } catch (Exception e) {
                String errorMsg = "Tool execution error: "
                        + (e instanceof BaseError be ? be.toString() : e.getMessage());
                Loggers.AGENT.error(errorMsg);
                Loggers.TOOL.info("Tool result: None");
                throw buildExecutionError(toolCall, errorMsg);
            }
        }

        String content = String.valueOf(result);
        ToolMessage toolMessage = ToolMessage.builder()
                .content(content)
                .toolCallId(toolCall.getId())
                .build();

        return new ToolExecutionEntry(result, toolMessage);
    }

    private static AbilityExecutionError buildExecutionError(ToolCall toolCall, String message) {
        return new AbilityExecutionError(
                StatusCode.AGENT_TOOL_EXECUTION_ERROR,
                message,
                ToolMessage.builder()
                        .content(message)
                        .toolCallId(toolCall.getId())
                        .build()
        );
    }

    private static Map<String, Object> parseToolArgs(String rawArgs) {
        if (rawArgs == null || rawArgs.isBlank()) {
            return new LinkedHashMap<>();
        }
        try {
            return MAPPER.readValue(rawArgs, new TypeReference<>() {});
        } catch (Exception ignored) {
            String normalized = normalizePythonLikeJson(rawArgs);
            if (normalized != null && !normalized.isBlank()) {
                try {
                    return MAPPER.readValue(normalized, new TypeReference<>() {});
                } catch (Exception ignoredAgain) {
                    return new LinkedHashMap<>();
                }
            }
            return new LinkedHashMap<>();
        }
    }

    private static String normalizePythonLikeJson(String raw) {
        String text = raw == null ? "" : raw.trim();
        if (text.isEmpty()) {
            return text;
        }
        text = text.replace("None", "null").replace("True", "true").replace("False", "false");
        text = text.replace('\'', '"');
        return text;
    }

    private static void logToolResult(Object result) {
        Loggers.TOOL.info("Tool result: " + String.valueOf(result));
    }

    private Tool getToolFromResourceMgr(String toolId, String tag) {
        Object toolObj = tag != null && !tag.isBlank()
                ? Runner.resourceMgr().getTool(toolId, tag, TagMatchStrategy.ALL)
                : Runner.resourceMgr().getTool(toolId);
        return toolObj instanceof Tool tool ? tool : null;
    }

    /**
     * Adapt the calling session for a subtask run (a workflow reached as a tool).
     * <p>Mirrors the reference {@code AbilityManager.adaptSubtaskSession}: an
     * {@link AgentSessionApi} is handed over as-is (the Runner asks it for its
     * workflow session), anything else collapses to its session id — the
     * workflow runs on a fresh session carrying that id.
     */
    private Object adaptSubtaskSession(Session session) {
        if (session instanceof AgentSessionApi) {
            return session;
        }
        return session != null ? session.getSessionId() : null;
    }

    private Object invokeTool(Tool tool, Map<String, Object> toolArgs, Session session) throws Exception {
        Map<String, Object> kwargs = new LinkedHashMap<>();
        if (session != null) {
            kwargs.put("session", session);
            SessionContextHolder.setCurrentSession(session);
        }
        try {
            return tool.invoke(toolArgs, kwargs);
        } finally {
            SessionContextHolder.clearCurrentSession();
        }
    }

    // ANDROID_PROFILE_BEGIN:cockipt_device
    private Tool resolveMcpToolByName(String toolName) {
        for (McpServerConfig mcpServer : mcpServers.values()) {
            try {
                String toolId = com.openjiuwen.core.runner.resourcemanager.ToolMgr.generateMcpToolId(
                        mcpServer.getServerId(),
                        mcpServer.getServerName(),
                        toolName
                );
                Tool directTool = getToolFromResourceMgr(toolId, null);
                if (directTool != null && directTool.getCard() != null) {
                    tools.put(directTool.getCard().getName(), directTool.getCard());
                    return directTool;
                }

                Object toolsObj = Runner.resourceMgr().getMcpTool(
                        List.of(toolName),
                        mcpServer.getServerId(),
                        mcpServer.getServerName(),
                        null,
                        TagMatchStrategy.ALL,
                        true
                );
                if (toolsObj instanceof List<?> toolList) {
                    for (Object toolObj : toolList) {
                        if (toolObj instanceof Tool tool && tool.getCard() != null) {
                            tools.put(tool.getCard().getName(), tool.getCard());
                            return tool;
                        }
                    }
                }
            } catch (Exception e) {
                Loggers.AGENT.warning("Failed to resolve MCP tool " + toolName
                        + " from server " + mcpServer.getServerName() + ": " + e.getMessage());
            }
        }
        return null;
    }

    // ANDROID_PROFILE_END
    private static String firstNonBlankArg(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
    }
}
