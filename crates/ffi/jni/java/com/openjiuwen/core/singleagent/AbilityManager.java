/*
 * agent-core-rust - API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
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
import com.fasterxml.jackson.core.JsonProcessingException;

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
    // ANDROID_PROFILE_BEGIN:l1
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
        boolean added = false;
        if (ability instanceof ToolCard toolCard) {
            added = addToolCard(toolCard);
        }
        // ANDROID_PROFILE_BEGIN:workflow
        else if (ability instanceof WorkflowCard wfCard) {
            added = addWorkflowCard(wfCard);
        }
        // ANDROID_PROFILE_END
        else if (ability instanceof AgentCard agentCard) {
            added = addAgentCard(agentCard);
        }
        // ANDROID_PROFILE_BEGIN:l1
        else if (ability instanceof McpServerConfig mcpConfig) {
            added = addMcpServerConfig(mcpConfig);
        }
        // ANDROID_PROFILE_END
        else {
            warnUnknownAbility(ability);
        }
        return added;
    }

    /**
     * 登记一个工具卡片。
     *
     * @param toolCard 工具卡片
     * @return 是否为新登记（此前不存在同名/同 id 条目）
     */
    private boolean addToolCard(ToolCard toolCard) {
        String key = abilityKey(toolCard.getName(), toolCard.getId());
        boolean added = !tools.containsKey(key);
        tools.put(key, toolCard);
        return added;
    }

    // ANDROID_PROFILE_BEGIN:workflow
    /**
     * 登记一个工作流卡片。
     *
     * @param wfCard 工作流卡片
     * @return 是否为新登记
     */
    private boolean addWorkflowCard(WorkflowCard wfCard) {
        String key = abilityKey(wfCard.getName(), wfCard.getId());
        boolean added = !workflows.containsKey(key);
        workflows.put(key, wfCard);
        return added;
    }
    // ANDROID_PROFILE_END

    /**
     * 登记一个 agent 卡片，并同步到 Rust 侧。
     *
     * @param agentCard agent 卡片
     * @return 是否为新登记
     */
    private boolean addAgentCard(AgentCard agentCard) {
        String key = abilityKey(agentCard.getName(), agentCard.getId());
        boolean added = !agents.containsKey(key);
        agents.put(key, agentCard);
        sinkAgentAbilityToRust(agentCard);
        return added;
    }

    // ANDROID_PROFILE_BEGIN:l1
    /**
     * 登记一个 MCP server 配置。
     *
     * @param mcpConfig MCP 配置
     * @return 是否为新登记
     */
    private boolean addMcpServerConfig(McpServerConfig mcpConfig) {
        String key = mcpConfig.getServerName();
        boolean added = !mcpServers.containsKey(key);
        mcpServers.put(key, mcpConfig);
        return added;
    }
    // ANDROID_PROFILE_END

    /**
     * 登记键：优先用名称，名称缺失时回退到 id。
     *
     * @param name 名称
     * @param id   id
     * @return 登记键
     */
    private static String abilityKey(String name, String id) {
        return (name == null || name.isBlank()) ? id : name;
    }

    /**
     * 记录一条未知能力类型的告警。
     *
     * @param ability 未识别的能力对象
     */
    private static void warnUnknownAbility(Object ability) {
        Loggers.AGENT.warning("Unknown ability type: "
                + (ability != null ? ability.getClass().getName() : "null"));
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
                    AgentAbilityArgs call = buildAgentAbilityArgs(inputs, agentId);
                    // ANDROID_PROFILE_BEGIN:a2a_remote
                    if (agentInstance instanceof com.openjiuwen.core.runner.drunner.remoteclient
                            .A2aCapableRemoteAgent remote
                            && remote.isStreamingEnabled()) {
                        return invokeA2aStreaming(remote, call.args(), agentId, name);
                    }
                    // ANDROID_PROFILE_END
                    AgentSessionApi childSession =
                            AgentSessionApi.create(call.conversationId(), null, agentCard);
                    return Runner.runAgent(agentInstance, call.args(), childSession, null);
                });
        try {
            Runner.resourceMgr().addTool(tool, "");
        } catch (IllegalStateException t) {
            Loggers.AGENT.warning("add(AgentCard) rust bridge failed for agent " + agentId + ": " + t);
        }
    }

    /** agent 能力调用的规整结果：回填后的调用参数，以及解析出的 conversation_id。 */
    private record AgentAbilityArgs(java.util.Map<String, Object> args, String conversationId) {
    }

    /**
     * 把工具入参规整成 agent 调用参数：用 {@code subtask} 回填 {@code query}，
     * 并按 (hostSession, agent) 解析 sticky 的 {@code conversation_id}。
     */
    private AgentAbilityArgs buildAgentAbilityArgs(java.util.Map<String, Object> inputs, String agentId) {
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
        if (conversationId.isBlank()) {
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
        if (conversationId.isBlank()) {
            conversationId = agentId;
        }
        args.put("conversation_id", conversationId);
        return new AgentAbilityArgs(args, conversationId);
    }

    // ANDROID_PROFILE_BEGIN:a2a_remote
    /**
     * A2A 远程 agent 的 streaming 分支：中途帧（display_style status/result）需要
     * 在 rust React 桥接期间实时回推，失败统一换成 {@link IllegalStateException}。
     */
    private Object invokeA2aStreaming(
            com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent remote,
            java.util.Map<String, Object> args, String agentId, String name) {
        // Prefer A2A streaming so mid-flight frames (display_style
        // status/result — gray italic DA plan + bold tool body) reach
        // the SA tool column while the rust React bridge is bound.
        // The host tool_call_id stays in args: the rust
        // client_stream strips it (never sent on the wire) and uses
        // it to pin the exact barge slot, so rust is the single
        // tool-column forwarder — no JVM onEvent round-trip.
        return ExceptionBoundary.recover("a2a.invokeStreaming", t -> {
            throw new IllegalStateException(
                    "A2A remote agent invokeStreaming failed (" + agentId + "): "
                            + t.getMessage(),
                    t);
        }, () -> {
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
        });
    }
    // ANDROID_PROFILE_END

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
        // ANDROID_PROFILE_BEGIN:l1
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
        // ANDROID_PROFILE_BEGIN:workflow
        if (result == null) result = workflows.get(name);
        // ANDROID_PROFILE_END
        if (result == null) result = agents.get(name);
        // ANDROID_PROFILE_BEGIN:l1
        if (result == null) result = mcpServers.get(name);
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
        // ANDROID_PROFILE_BEGIN:l1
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
        appendToolCardInfos(toolInfos, names);
        // ANDROID_PROFILE_BEGIN:workflow
        appendWorkflowInfos(toolInfos, names);
        // ANDROID_PROFILE_END
        appendAgentInfos(toolInfos, names);
        // ANDROID_PROFILE_BEGIN:l1
        appendMcpServerInfos(toolInfos, names, mcpServerName);
        // ANDROID_PROFILE_END
        return toolInfos;
    }

    /**
     * 收集已注册 {@link ToolCard} 的 toolInfo。
     *
     * @param toolInfos 结果列表
     * @param names     可选名称过滤；{@code null} 时收集全部
     */
    private void appendToolCardInfos(List<ToolInfo> toolInfos, List<String> names) {
        for (ToolCard toolCard : tools.values()) {
            if (names == null || names.contains(toolCard.getName())) {
                appendToolInfo(toolInfos, toolCard.toolInfo());
            }
        }
    }

    // ANDROID_PROFILE_BEGIN:workflow
    /**
     * 收集已注册 {@link WorkflowCard} 的 toolInfo。
     *
     * @param toolInfos 结果列表
     * @param names     可选名称过滤；{@code null} 时收集全部
     */
    private void appendWorkflowInfos(List<ToolInfo> toolInfos, List<String> names) {
        for (WorkflowCard wfCard : workflows.values()) {
            if (names == null || names.contains(wfCard.getName())) {
                appendToolInfo(toolInfos, wfCard.toolInfo());
            }
        }
    }
    // ANDROID_PROFILE_END

    /**
     * 收集已注册 {@link AgentCard} 的 toolInfo。
     *
     * @param toolInfos 结果列表
     * @param names     可选名称过滤；{@code null} 时收集全部
     */
    private void appendAgentInfos(List<ToolInfo> toolInfos, List<String> names) {
        for (AgentCard agentCard : agents.values()) {
            if (names == null || names.contains(agentCard.getName())) {
                // AgentCard.toolInfo() is declared to return Object (inherits BaseCard.toolInfo():Object)
                // - match agent-core-java's defensive instanceof check rather than a direct cast.
                appendToolInfo(toolInfos, agentCard.toolInfo());
            }
        }
    }

    // ANDROID_PROFILE_BEGIN:l1
    /**
     * 按 server 名称过滤后收集 MCP 工具的 toolInfo。
     *
     * @param toolInfos     结果列表
     * @param names         可选工具名称过滤；{@code null} 时收集全部
     * @param mcpServerName 可选 server 名称过滤；{@code null} 时收集全部 server
     */
    private void appendMcpServerInfos(List<ToolInfo> toolInfos, List<String> names, String mcpServerName) {
        for (McpServerConfig mcpServer : mcpServers.values()) {
            if (mcpServerName == null || mcpServerName.equals(mcpServer.getServerName())) {
                appendMcpToolInfos(toolInfos, names, mcpServer);
            }
        }
    }
    // ANDROID_PROFILE_END

    // ANDROID_PROFILE_BEGIN:l1
    /** Surface MCP tools for one server: query ResourceMgr, cache each card. */
    private void appendMcpToolInfos(List<ToolInfo> toolInfos, List<String> names, McpServerConfig mcpServer) {
        Throwable failure = ExceptionBoundary.attemptRun("resourceMgr.getMcpTool", () -> {
            Object mcpTools = Runner.resourceMgr().getMcpTool(new com.openjiuwen.core.runner.resourcemanager.ResourceMgr.McpToolQuery(
                    names,
                    mcpServer.getServerId(),
                    mcpServer.getServerName(),
                    null,
                    TagMatchStrategy.ALL,
                    true
            ));
            if (mcpTools instanceof List<?> toolList) {
                for (Object toolObj : toolList) {
                    cacheMcpToolInfo(toolInfos, toolObj);
                }
            } else {
                cacheMcpToolInfo(toolInfos, mcpTools);
            }
        });
        if (failure != null) {
            Loggers.AGENT.warning("Failed to list MCP tool infos for server " + mcpServer.getServerName()
                    + ": " + failure.getMessage());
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
            result = executeRegisteredToolCall(tools.get(toolName), toolCall, toolArgs, session, tag);
        }
        // ANDROID_PROFILE_BEGIN:workflow
        else if (workflows.containsKey(toolName)) {
            result = executeWorkflowCall(workflows.get(toolName), toolCall, toolArgs, session);
        }
        // ANDROID_PROFILE_END
        else if (agents.containsKey(toolName)) {
            result = executeAgentCall(agents.get(toolName), toolCall, toolArgs, session);
        }
        // ANDROID_PROFILE_BEGIN:l1
        else if (!mcpServers.isEmpty()) {
            result = executeMcpServerCall(toolCall, toolArgs, session, tag);
        } else if (mcpServers.containsKey(toolName)) {
            throw buildExecutionError(toolCall, "MCP tool execution not yet implemented: " + toolName);
        }
        // ANDROID_PROFILE_END
        else {
            result = executeFallbackToolCall(toolCall, toolArgs, session, tag);
        }

        String content = String.valueOf(result);
        ToolMessage toolMessage = ToolMessage.builder()
                .content(content)
                .toolCallId(toolCall.getId())
                .build();

        return new ToolExecutionEntry(result, toolMessage);
    }

    /** 已注册 {@link ToolCard} 的分支：按 tag 从资源管理器取工具实例后执行。 */
    private Object executeRegisteredToolCall(ToolCard toolCard, ToolCall toolCall,
            Map<String, Object> toolArgs, Session session, String tag) {
        String toolId = toolCard.getId() != null ? toolCard.getId() : toolCard.getName();
        java.util.Optional<Tool> tool = getToolFromResourceMgr(toolId, tag);
        if (tool.isEmpty()) {
            throw buildExecutionError(toolCall, "Tool instance not found in resource_mgr: " + toolId);
        }
        return invokeToolForCall(tool.get(), toolCall, toolArgs, session);
    }

    // ANDROID_PROFILE_BEGIN:workflow
    /** 已注册 {@link WorkflowCard} 的分支：按 workflow id 经 Runner 执行工作流。 */
    private Object executeWorkflowCall(WorkflowCard workflowCard, ToolCall toolCall,
            Map<String, Object> toolArgs, Session session) {
        String workflowId = workflowCard.getId() != null ? workflowCard.getId() : workflowCard.getName();
        // The workflow must be registered in resourceMgr (Runner.runWorkflow
        // resolves the id there); a miss surfaces as a BaseError below.
        return runWorkflowForCall(workflowId, toolCall, toolArgs, session);
    }
    // ANDROID_PROFILE_END

    /** 已注册 {@link AgentCard} 的分支：按 agent id 取实例后执行 agent-to-agent 调用。 */
    private Object executeAgentCall(AgentCard agentCard, ToolCall toolCall,
            Map<String, Object> toolArgs, Session session) {
        String agentId = agentCard.getId() != null ? agentCard.getId() : agentCard.getName();
        Object agentInstance = Runner.resourceMgr().getAgent(agentId);
        if (agentInstance == null) {
            throw buildExecutionError(toolCall, "Agent instance not found in resource_mgr: " + agentId);
        }
        return runAgentForCall(agentInstance, agentCard, toolCall, toolArgs, session);
    }

    // ANDROID_PROFILE_BEGIN:l1
    /** MCP 分支：先按工具名解析 MCP 工具，解析不到再回退到资源管理器里的同名工具。 */
    private Object executeMcpServerCall(ToolCall toolCall, Map<String, Object> toolArgs,
            Session session, String tag) {
        String toolName = toolCall.getName();
        java.util.Optional<Tool> tool = resolveMcpToolByName(toolName);
        if (tool.isPresent()) {
            return invokeToolForCall(tool.get(), toolCall, toolArgs, session);
        }
        if (mcpServers.containsKey(toolName)) {
            throw buildExecutionError(toolCall,
                    "MCP server name is not directly executable: " + toolName
                            + ". Call one of its tools instead.");
        }
        java.util.Optional<Tool> fallbackTool = getToolFromResourceMgr(toolName, tag);
        if (fallbackTool.isEmpty()) {
            throw buildExecutionError(toolCall, "Ability not found in resource_mgr: " + toolName);
        }
        return invokeToolForCall(fallbackTool.get(), toolCall, toolArgs, session);
    }
    // ANDROID_PROFILE_END

    /** 兜底分支：未登记类型的工具，按名从资源管理器取实例执行。 */
    private Object executeFallbackToolCall(ToolCall toolCall, Map<String, Object> toolArgs,
            Session session, String tag) {
        String toolName = toolCall.getName();
        java.util.Optional<Tool> tool = getToolFromResourceMgr(toolName, tag);
        if (tool.isEmpty()) {
            throw buildExecutionError(toolCall, "Ability not found in resource_mgr: " + toolName);
        }
        return invokeToolForCall(tool.get(), toolCall, toolArgs, session);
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
        Map<String, Object> parsed;
        try {
            return MAPPER.readValue(rawArgs, new TypeReference<>() {});
        } catch (JsonProcessingException ignored) {
            parsed = parseNormalizedToolArgs(rawArgs);
        }
        return parsed;
    }

    /**
     * 把 Python 风格字面量归一化后再解析一次 tool arguments。
     *
     * @param rawArgs 原始参数文本
     * @return 解析结果；归一化后仍无法解析时返回空参数表
     */
    private static Map<String, Object> parseNormalizedToolArgs(String rawArgs) {
        String normalized = normalizePythonLikeJson(rawArgs);
        if (normalized == null || normalized.isBlank()) {
            return new LinkedHashMap<>();
        }
        try {
            return MAPPER.readValue(normalized, new TypeReference<>() {});
        } catch (JsonProcessingException ignoredAgain) {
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

    /**
     * 从资源管理器按 id/tag 取工具实例。
     *
     * @param toolId 工具 id
     * @param tag    可选的 tag 过滤
     * @return 取到的工具；资源管理器里没有匹配实例时返回 {@link java.util.Optional#empty()}
     */
    private java.util.Optional<Tool> getToolFromResourceMgr(String toolId, String tag) {
        Object toolObj = tag != null && !tag.isBlank()
                ? Runner.resourceMgr().getTool(toolId, tag, TagMatchStrategy.ALL)
                : Runner.resourceMgr().getTool(toolId);
        return toolObj instanceof Tool tool
                ? java.util.Optional.of(tool)
                : java.util.Optional.empty();
    }

    /**
     * Adapt the calling session for a subtask run (a workflow reached as a tool).
     * <p>Mirrors the reference {@code AbilityManager.adaptSubtaskSession}: an
     * {@link AgentSessionApi} is handed over as-is (the Runner asks it for its
     * workflow session), anything else collapses to its session id — the
     * workflow runs on a fresh session carrying that id.
     *
     * @param session 调用方 session
     * @return 原 session（{@link AgentSessionApi}）或 session id；没有可用 session 时
     *         返回 {@link java.util.Optional#empty()}
     */
    private java.util.Optional<Object> adaptSubtaskSession(Session session) {
        if (session instanceof AgentSessionApi) {
            return java.util.Optional.of(session);
        }
        return session != null
                ? java.util.Optional.ofNullable(session.getSessionId())
                : java.util.Optional.empty();
    }

    /** 经统一异常边界执行 {@code Tool#invoke}（该接口沿用 {@code throws Exception} 签名）。 */
    private Object invokeTool(Tool tool, Map<String, Object> toolArgs, Session session) {
        Map<String, Object> kwargs = new LinkedHashMap<>();
        if (session != null) {
            kwargs.put("session", session);
            SessionContextHolder.setCurrentSession(session);
        }
        try {
            return ExceptionBoundary.call("tool.invoke", () -> tool.invoke(toolArgs, kwargs));
        } finally {
            SessionContextHolder.clearCurrentSession();
        }
    }

    /** 工具执行：失败统一转成工具执行错误（原各分支重复的 try/catch 收敛到这里）。 */
    private Object invokeToolForCall(Tool tool, ToolCall toolCall,
            Map<String, Object> toolArgs, Session session) {
        Object result = ExceptionBoundary.recover("tool.invoke", t -> {
            String errorMsg = "Tool execution error: "
                    + (t instanceof BaseError be ? be.toString() : t.getMessage());
            Loggers.AGENT.error(errorMsg);
            Loggers.TOOL.info("Tool result: None");
            throw buildExecutionError(toolCall, errorMsg);
        }, () -> invokeTool(tool, toolArgs, session));
        logToolResult(result);
        return result;
    }

    // ANDROID_PROFILE_BEGIN:workflow
    /** workflow 执行：失败统一转成工具执行错误。 */
    private Object runWorkflowForCall(String workflowId, ToolCall toolCall,
            Map<String, Object> toolArgs, Session session) {
        return ExceptionBoundary.recover("workflow.execute", t -> {
            String errorMsg = "Workflow execution error: "
                    + (t instanceof BaseError be ? be.toString() : t.getMessage());
            Loggers.AGENT.error(errorMsg);
            Loggers.TOOL.info("Tool result: None");
            throw buildExecutionError(toolCall, errorMsg);
        }, () -> Runner.runWorkflow(workflowId, toolArgs, adaptSubtaskSession(session).orElse(null), null));
    }
    // ANDROID_PROFILE_END


    /** agent 执行：失败统一转成工具执行错误。 */
    private Object runAgentForCall(Object agentInstance, AgentCard agentCard, ToolCall toolCall,
            Map<String, Object> toolArgs, Session session) {
        return ExceptionBoundary.recover("agent.invoke", t -> {
            String errorMsg = "Agent execution error: "
                    + (t instanceof BaseError be ? be.toString() : t.getMessage());
            Loggers.AGENT.error(errorMsg);
            Loggers.TOOL.info("Tool result: None");
            throw buildExecutionError(toolCall, errorMsg);
        }, () -> {
            String childSessionId = session != null
                    ? session.getSessionId() + ":" + toolCall.getId()
                    : "default_session:" + toolCall.getId();
            toolArgs.put("conversation_id", childSessionId);
            AgentSessionApi childSession = AgentSessionApi.create(childSessionId, null, agentCard);
            return Runner.runAgent(agentInstance, toolArgs, childSession, null);
        });
    }

    // ANDROID_PROFILE_BEGIN:l1
    /**
     * 按工具名在所有已注册的 MCP server 里查找可执行实例。
     *
     * @return 命中的工具；所有 server 都没有时返回 {@link java.util.Optional#empty()}
     */
    private java.util.Optional<Tool> resolveMcpToolByName(String toolName) {
        for (McpServerConfig mcpServer : mcpServers.values()) {
            java.util.Optional<Tool> resolved = ExceptionBoundary.recover("resourceMgr.getMcpTool", t -> {
                Loggers.AGENT.warning("Failed to resolve MCP tool " + toolName
                        + " from server " + mcpServer.getServerName() + ": " + t.getMessage());
                return java.util.Optional.<Tool>empty();
            }, () -> resolveMcpToolFromServer(toolName, mcpServer));
            if (resolved.isPresent()) {
                return resolved;
            }
        }
        return java.util.Optional.empty();
    }

    /** 从单个 MCP server 里解析工具实例（先按生成 id 直取，再按名字列表查询）。 */
    private java.util.Optional<Tool> resolveMcpToolFromServer(String toolName, McpServerConfig mcpServer) {
        String toolId = com.openjiuwen.core.runner.resourcemanager.ToolMgr.generateMcpToolId(
                mcpServer.getServerId(),
                mcpServer.getServerName(),
                toolName
        );
        java.util.Optional<Tool> directTool = getToolFromResourceMgr(toolId, null);
        if (directTool.isPresent() && directTool.get().getCard() != null) {
            tools.put(directTool.get().getCard().getName(), directTool.get().getCard());
            return directTool;
        }
        // 只取首个候选，避免「最多一次迭代的循环」写法。
        List<Tool> candidates = mcpToolsFrom(toolName, mcpServer);
        if (!candidates.isEmpty()) {
            Tool tool = candidates.get(0);
            tools.put(tool.getCard().getName(), tool.getCard());
            return java.util.Optional.of(tool);
        }
        return java.util.Optional.empty();
    }

    /** 从指定 MCP server 取回可用的 Tool 列表（只保留有 card 的）。 */
    private List<Tool> mcpToolsFrom(String toolName, McpServerConfig mcpServer) {
        Object toolsObj = Runner.resourceMgr().getMcpTool(new com.openjiuwen.core.runner.resourcemanager.ResourceMgr.McpToolQuery(
                List.of(toolName),
                mcpServer.getServerId(),
                mcpServer.getServerName(),
                null,
                TagMatchStrategy.ALL,
                true
        ));
        if (!(toolsObj instanceof List<?> toolList)) {
            return List.of();
        }
        List<Tool> resolved = new ArrayList<>();
        for (Object toolObj : toolList) {
            if (toolObj instanceof Tool tool && tool.getCard() != null) {
                resolved.add(tool);
            }
        }
        return resolved;
    }

    // ANDROID_PROFILE_END
    /**
     * 取第一个非空白入参值。
     *
     * @param value 入参值
     * @return 去掉首尾空白后的值；缺失或空白时返回空串，调用方用 {@code isBlank()} 判断
     */
    private static String firstNonBlankArg(Object value) {
        if (value == null) {
            return "";
        }
        return String.valueOf(value).trim();
    }
}
