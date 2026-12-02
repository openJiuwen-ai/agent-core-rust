/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner.resourcemanager;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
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
import com.openjiuwen.core.workflow.Workflow;
import com.openjiuwen.core.workflow.WorkflowCard;
import com.openjiuwen.core.workflow.WorkflowUtils;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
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

    private final Map<String, Tool> toolRegistry =
            Collections.synchronizedMap(new LinkedHashMap<>());
    private final ConcurrentHashMap<String, Tool> toolRegistryWithTag = new ConcurrentHashMap<>();
    /** SysOperation instances keyed by their card id. */
    private final ConcurrentHashMap<String, SysOperation> sysOpRegistry = new ConcurrentHashMap<>();
    /** Agent factories keyed by agent card id (Java-side holding tank). */
    private final ConcurrentHashMap<String, AgentEntry> agentRegistry = new ConcurrentHashMap<>();

    // Android L0/L1 源码不生成工作流资源注册表；桌面版保留完整接口。
    // ANDROID_PROFILE_BEGIN:workflow
    /** Workflow factories keyed by workflow card id (Java-side holding tank). */
    private final ConcurrentHashMap<String, WorkflowHolder> workflowRegistry = new ConcurrentHashMap<>();
    // ANDROID_PROFILE_END

    // Android L0 源码不包含 MCP 类型；cockipt_device / L1 及以上才生成 MCP 装配状态。
    // ANDROID_PROFILE_BEGIN:mcp
    /** MCP server registrations keyed by serverId, holding the live client and discovered tools. */
    private final ConcurrentHashMap<String, McpServerResource> mcpServerResources = new ConcurrentHashMap<>();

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
    // ANDROID_PROFILE_END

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

    // Android L0/L1 的 ResourceMgr 不包含 workflow 内部状态或公开类型。
    // ANDROID_PROFILE_BEGIN:workflow
    /**
     * A registered workflow: its card, lazy supplier, owner tag, and cached instance.
     * <p>Internal holder; {@link WorkflowEntry} is the public registration pair the
     * reference {@code ResourceMgr} exposes.
     */
    private static final class WorkflowHolder {
        final WorkflowCard card;
        final Supplier<Workflow> supplier;
        final Object tag;
        final java.util.concurrent.atomic.AtomicReference<Workflow> instance =
                new java.util.concurrent.atomic.AtomicReference<>();

        WorkflowHolder(WorkflowCard card, Supplier<Workflow> supplier, Object tag) {
            this.card = card;
            this.supplier = supplier;
            this.tag = tag;
        }
    }

    /**
     * A workflow registration: its card and the factory that builds the instance.
     * <p>Mirrors the reference {@code WorkflowEntry} record
     * ({@code com.openjiuwen.core.runner.resourcemanager.ResourceMgr.WorkflowEntry}).
     *
     * @param card     the workflow card
     * @param provider the factory that builds the workflow instance
     */
    public record WorkflowEntry(WorkflowCard card, Supplier<Workflow> provider) {
    }
    // ANDROID_PROFILE_END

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
     * Sink a Java tool instance into the Rust {@code Runner::global()} resource
     * manager. MCP tools backed by {@link com.openjiuwen.jni.JniMcpClient} are
     * registered as native Rust {@code McpTool} via
     * {@link #sinkMcpToolsToRust} instead — skip the callback bridge so duplex
     * {@code AsyncMcpTool} can attach.
     */
    private void sinkToolInstanceToRust(Tool tool, String tag) {
        // cockipt_device / L1 起支持 MCP 原生工具；L0 仍将普通 Java Tool 作为 callback 工具注册。
        // ANDROID_PROFILE_BEGIN:mcp
        if (tool instanceof McpTool mcpTool
                && mcpTool.getMcpClient() instanceof com.openjiuwen.jni.JniMcpClient) {
            return;
        }
        // ANDROID_PROFILE_END
        ExceptionBoundary.recoverRun("addTool(rust bridge)", t ->
                com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                        "addTool (rust dispatch bridge) failed for tool "
                                + tool.getCard().getName() + ": " + t),
                () -> com.openjiuwen.jni.JniRunner.nativeAddCallbackTool(
                        toJniCallback(tool), toolCardJson(tool), tag == null ? "" : tag));
    }

    // Android L0 的 ResourceMgr 不依赖 MCP JNI 桥接类；cockipt_device 起启用。
    // ANDROID_PROFILE_BEGIN:mcp
    /**
     * Register discovered MCP tool cards as native Rust {@code McpTool}
     * instances sharing the live {@link com.openjiuwen.jni.JniMcpClient} handle.
     */
    private void sinkMcpToolsToRust(
            com.openjiuwen.jni.JniMcpClient client,
            List<McpToolCard> cards,
            String tag) {
        if (cards == null || cards.isEmpty()) {
            return;
        }
        ExceptionBoundary.recoverRun("addMcpServer(rust bridge)", t ->
                com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                        "addMcpServer (rust McpTool bridge) failed: " + t.getMessage()),
                () -> {
                    String json = com.openjiuwen.core.common.schema.BridgeMappers.SNAKE.writeValueAsString(cards);
                    com.openjiuwen.jni.JniRunnerMcp.nativeRegisterMcpTools(
                            client.getHandle(), json, tag == null ? "" : tag);
                });
    }
    // ANDROID_PROFILE_END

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
                } catch (IllegalStateException e) {
                    return SINK_GSON.toJson(Map.of("error",
                            e.getMessage() != null ? e.getMessage() : e.toString()));
                }
            };
        }
        return inputsJson -> ExceptionBoundary.recover("tool.invoke", t -> SINK_GSON.toJson(Map.of("error",
                t.getMessage() != null ? t.getMessage() : t.toString())), () -> {
            @SuppressWarnings("unchecked")
            Map<String, Object> inputs = SINK_GSON.fromJson(inputsJson, Map.class);
            Object result = tool.invoke(inputs, Map.of());
            return toolResultToJson(result);
        });
    }

    /** Gson for the dispatch bridge's callback/card (de)serialization. */
    private static final com.google.gson.Gson SINK_GSON =
            new com.google.gson.GsonBuilder().disableHtmlEscaping().create();

    /** Build the JSON card descriptor the Rust {@code nativeAddCallbackTool} expects. */
    private static String toolCardJson(Tool tool) {
        ToolCard card = tool.getCard();
        String cardId = card.getId() != null ? card.getId() : "";
        String cardName = card.getName() != null ? card.getName() : "";
        String cardDescription = card.getDescription() != null ? card.getDescription() : "";
        Object cardInputParams = card.getInputParams() != null ? card.getInputParams() : Map.of();
        return SINK_GSON.toJson(Map.of(
                "id", cardId,
                "name", cardName,
                "description", cardDescription,
                "input_params", cardInputParams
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
        synchronized (toolRegistry) {
            for (Tool t : toolRegistry.values()) {
                if (t != null && seen.add(t)) {
                    result.add(t);
                }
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
        if (entry == null) {
            throw new IllegalStateException("getAgent() returned no value");
        }
        return entry.instance.updateAndGet(v -> v != null ? v : entry.supplier.get());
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
            throw new IllegalStateException("getAgent() returned no value");
        }
        AgentEntry entry = agentRegistry.remove(String.valueOf(agentId));
        if (entry == null) {
            throw new IllegalStateException("removeAgent() returned no value");
        }
        return entry.instance.get();
    }

    // Android L0/L1 不暴露工作流资源管理 API。
    // ANDROID_PROFILE_BEGIN:workflow
    // ========== Workflow registration ==========

    /**
     * Register a workflow card with a lazy supplier. The supplier builds the
     * workflow instance on first {@link #getWorkflow}; the instance is then
     * cached and every later run reuses it.
     * <p>Mirrors the reference {@code ResourceMgr.addWorkflow}, except that the
     * three input checks <b>throw</b> here (as they do in the reference) instead
     * of answering an {@code Error}: the one deviation from the older lenient
     * {@link #addAgent} in this file.
     *
     * @param card     the workflow card; its id is the registry key
     * @param workflow supplier that builds the workflow instance
     * @param tag      optional owner tag
     * @return {@code Ok(card)} on success
     * @throws com.openjiuwen.core.common.exception.BaseError
     *         ({@code RESOURCE_CARD_VALUE_INVALID} / {@code RESOURCE_ID_VALUE_INVALID}
     *         / {@code RESOURCE_PROVIDER_INVALID}) when an argument is unusable
     */
    public Result<WorkflowCard> addWorkflow(WorkflowCard card,
                                            Supplier<Workflow> workflow,
                                            Object tag) {
        if (card == null) {
            throw ErrorHelper.buildError(StatusCode.RESOURCE_CARD_VALUE_INVALID,
                    "resource_type", "workflow", "reason", "card must not be null");
        }
        if (card.getId() == null || card.getId().isBlank()) {
            throw ErrorHelper.buildError(StatusCode.RESOURCE_ID_VALUE_INVALID,
                    "resource_type", "workflow", "reason", "card id must not be blank");
        }
        if (workflow == null) {
            throw ErrorHelper.buildError(StatusCode.RESOURCE_PROVIDER_INVALID,
                    "resource_type", "workflow", "reason", "provider must not be null");
        }
        workflowRegistry.put(card.getId(), new WorkflowHolder(card, workflow, tag));
        return new Ok<>(card);
    }

    /**
     * Register several workflows in one call. Mirrors the reference
     * {@code ResourceMgr.addWorkflows} (including its throw on an empty list —
     * a {@code List} return type cannot carry the failure).
     *
     * @param workflows the registrations; must be non-empty
     * @param tag       optional owner tag
     * @return one {@code Ok(card)} per registration, in input order
     * @throws com.openjiuwen.core.common.exception.BaseError
     *         ({@code RESOURCE_PROVIDER_INVALID}) when the list is null or empty
     */
    public List<Result<WorkflowCard>> addWorkflows(List<WorkflowEntry> workflows, Object tag) {
        if (workflows == null || workflows.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.RESOURCE_PROVIDER_INVALID,
                    "resource_type", "workflow", "reason", "cannot be empty");
        }
        List<Result<WorkflowCard>> results = new ArrayList<>(workflows.size());
        for (WorkflowEntry entry : workflows) {
            results.add(addWorkflow(entry.card(), entry.provider(), tag));
        }
        return results;
    }

    /**
     * Resolve a registered workflow instance by id (building it on first use),
     * falling back to a versioned key (see {@link #findWorkflowByAlternateId}).
     * <p>Mirrors the reference {@code ResourceMgr.getWorkflow(String)}.
     *
     * @param workflowId the workflow id, or its versioned key {@code <id>_<version>}
     * @return the workflow instance, or {@code null} if not found
     */
    public Object getWorkflow(String workflowId) {
        return getWorkflow(workflowId, null, TagMatchStrategy.ALL);
    }

    /**
     * Resolve a registered workflow instance by id (tag/strategy ignored —
     * direct id lookup, matching the simplified agent-core-rust model).
     */
    public Object getWorkflow(String workflowId, Object tag, TagMatchStrategy tagMatchStrategy) {
        Object workflow = innerGetWorkflow(workflowId);
        return workflow != null ? workflow : findWorkflowByAlternateId(workflowId);
    }

    /**
     * Remove a registered workflow by id. Returns the cached instance (or null).
     */
    public Object removeWorkflow(Object workflowId, Object tag,
                                 TagMatchStrategy tagMatchStrategy,
                                 boolean shouldSkipMissingTag) {
        if (workflowId == null) {
            throw new IllegalStateException("getWorkflow() returned no value");
        }
        WorkflowHolder holder = workflowRegistry.remove(String.valueOf(workflowId));
        if (holder == null) {
            throw new IllegalStateException("removeWorkflow() returned no value");
        }
        return holder.instance.get();
    }

    /** Direct id lookup; builds the instance on first use. */
    private Object innerGetWorkflow(String workflowId) {
        WorkflowHolder holder = workflowId == null ? null : workflowRegistry.get(workflowId);
        if (holder == null) {
            throw new IllegalStateException("innerGetWorkflow() returned no value");
        }
        return holder.instance.updateAndGet(v -> v != null ? v : holder.supplier.get());
    }

    /**
     * Resolve a workflow registered under a versioned key: a card registered as
     * {@code wf} with version {@code 1.0.0} is also reachable as {@code wf_1.0.0}.
     * Mirrors the reference {@code ResourceMgr.findWorkflowByAlternateId}.
     */
    private Object findWorkflowByAlternateId(String workflowId) {
        if (workflowId == null || workflowId.isBlank()) {
            throw new IllegalStateException("findWorkflowByAlternateId() returned no value");
        }
        for (String registeredId : workflowRegistry.keySet()) {
            WorkflowHolder holder = workflowRegistry.get(registeredId);
            if (holder == null) {
                continue;
            }
            String baseId = deriveWorkflowBaseId(registeredId, holder.card.getVersion());
            String versionedId = WorkflowUtils.generateWorkflowKey(baseId, holder.card.getVersion());
            if (!workflowId.equals(baseId) && !workflowId.equals(versionedId)) {
                continue;
            }
            Object workflow = innerGetWorkflow(registeredId);
            if (workflow != null) {
                return workflow;
            }
        }
        throw new IllegalStateException("findWorkflowByAlternateId() returned no value");
    }

    /** Strip a trailing {@code _<version>} suffix from a registered id, if any. */
    private String deriveWorkflowBaseId(String registeredId, String version) {
        if (registeredId == null || version == null || version.isBlank()) {
            return registeredId;
        }
        String suffix = "_" + version;
        if (registeredId.endsWith(suffix) && registeredId.length() > suffix.length()) {
            return registeredId.substring(0, registeredId.length() - suffix.length());
        }
        return registeredId;
    }

    // ANDROID_PROFILE_END

    // Android L0 不暴露 MCP 工具查询 API；cockipt_device 起启用。
    // ANDROID_PROFILE_BEGIN:mcp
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
    /** 查询 MCP 工具的入参。 */
    public record McpToolQuery(Object name, Object serverId, Object serverName, Object tag,
            TagMatchStrategy tagMatchStrategy, boolean shouldSkipMissingTag) {
    }

    public Object getMcpTool(McpToolQuery query) {
        Object name = query.name();
        Object serverId = query.serverId();
        Object serverName = query.serverName();
        Object tag = query.tag();
        TagMatchStrategy tagMatchStrategy = query.tagMatchStrategy();
        boolean shouldSkipMissingTag = query.shouldSkipMissingTag();
        String sid = serverId == null ? "" : String.valueOf(serverId);
        String sname = serverName == null ? "" : String.valueOf(serverName);

        // Normalize the requested names (null/empty = all tools of the server).
        List<String> requestedNames = normalizeToolNames(name);
        List<Tool> resolved = new ArrayList<>();
        McpServerResource res = mcpServerResources.get(sid);
        if (res != null) {
            collectRegisteredTools(res, requestedNames, resolved);
        } else if (!requestedNames.isEmpty()) {
            collectFallbackTools(sid, sname, requestedNames, resolved);
        }
        return resolved;
    }

    /**
     * 归一化请求的 MCP 工具名。
     *
     * @param name 工具名，可能是 List、单值或 null
     * @return 归一化后的工具名列表；空列表表示不过滤（取服务端的全部工具）
     */
    private static List<String> normalizeToolNames(Object name) {
        List<String> requestedNames = new ArrayList<>();
        if (name instanceof List<?> list) {
            for (Object n : list) {
                if (n != null) {
                    requestedNames.add(String.valueOf(n));
                }
            }
        } else if (name != null) {
            requestedNames.add(String.valueOf(name));
        }
        return requestedNames;
    }

    /**
     * 从已注册的 MCP 服务端资源里按名称过滤工具。
     *
     * @param res            已注册的服务端资源
     * @param requestedNames 请求的工具名，空表示取全部
     * @param resolved       结果收集容器
     */
    private static void collectRegisteredTools(McpServerResource res, List<String> requestedNames,
            List<Tool> resolved) {
        for (Tool tool : res.tools) {
            String toolName = tool.getCard() != null ? tool.getCard().getName() : null;
            if (requestedNames.isEmpty() || (toolName != null && requestedNames.contains(toolName))) {
                resolved.add(tool);
            }
        }
    }

    /**
     * 兜底路径：拼出复合 id 后到工具注册表里查。
     *
     * @param sid            服务端 id
     * @param sname          服务端名
     * @param requestedNames 请求的工具名
     * @param resolved       结果收集容器
     */
    private void collectFallbackTools(String sid, String sname, List<String> requestedNames,
            List<Tool> resolved) {
        for (String toolName : requestedNames) {
            String toolId = ToolMgr.generateMcpToolId(sid, sname, toolName);
            Tool tool = toolRegistry.get(toolId);
            if (tool != null) {
                resolved.add(tool);
            }
        }
    }

    // ANDROID_PROFILE_END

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
            throw new IllegalStateException("getMcpTool() returned no value");
        }
        String id = String.valueOf(toolId);
        Tool removed = toolRegistry.remove(id);
        toolRegistryWithTag.values().removeIf(t -> t == removed);
        return removed;
    }

    // MCP 服务端注册及生命周期属于 cockipt_device / L1 及以上档位。
    // ANDROID_PROFILE_BEGIN:mcp
    /**
     * Add an MCP server and discover its tools.
     * <p>Mirrors agent-core-java's {@code addMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> addMcpServer(Object serverConfig, Object tag, Double expiryTime) throws java.io.IOException {
        if (!(serverConfig instanceof McpServerConfig config)) {
            return List.of(new Error<>(new IllegalArgumentException(
                    "addMcpServer expects McpServerConfig, got: "
                            + (serverConfig == null ? "null" : serverConfig.getClass().getName()))));
        }
        String serverId = config.getServerId() != null ? config.getServerId() : config.getServerName();
        String serverName = config.getServerName() != null ? config.getServerName() : serverId;

        // Idempotent: if already registered, return Ok without re-connecting.
        if (serverId != null && mcpServerResources.containsKey(serverId)) {
            return List.of(new Ok<>(serverId));
        }
        return connectAndRegisterMcpServer(config, serverId, serverName, tag);
    }

    /** 一次 MCP 服务端发现的结果：成功时 {@code error} 为 null，失败时 {@code error} 是要返回的错误列表。 */
    private record McpDiscovery(McpClient client, List<Object> cards, List<Result<String>> error) {
    }

    /**
     * 连接 MCP 服务端并拉取工具卡片；失败时按原有错误类型返回错误列表。
     *
     * @param config     服务端配置
     * @param serverName 服务端名（拼错误消息用）
     * @return 发现结果；{@code error} 非 null 表示连接或拉取失败
     * @throws java.io.IOException 客户端连接时抛出的 IO 异常照旧上抛
     */
    private McpDiscovery discoverMcpClient(McpServerConfig config, String serverName) throws java.io.IOException {
        McpDiscovery connected = connectMcpClient(config, serverName);
        if (connected.error() != null) {
            return connected;
        }
        return listMcpCards(connected.client());
    }

    /**
     * 创建并连接 MCP 客户端。
     *
     * @param config     服务端配置
     * @param serverName 服务端名（拼错误消息用）
     * @return 连接结果；{@code error} 非 null 表示创建或连接失败
     * @throws java.io.IOException 客户端连接时抛出的 IO 异常照旧上抛
     */
    private McpDiscovery connectMcpClient(McpServerConfig config, String serverName) throws java.io.IOException {
        try {
            // Rust path: OfficialMcpClientFactory returns a JniMcpClient (rmcp-backed)
            // for streamable_http / stdio. This is the "core sinks to Rust" path.
            McpClient client = com.openjiuwen.core.foundation.tool.mcp.sdk.OfficialMcpClientFactory.create(config);
            if (!client.connect()) {
                return new McpDiscovery(client, null, List.of(new Error<>(new RuntimeException(
                        "MCP server connect returned false: " + serverName + " @ " + config.getServerPath()))));
            }
            return new McpDiscovery(client, null, null);
        } catch (IllegalStateException e) {
            return new McpDiscovery(null, null, List.of(new Error<>(e)));
        }
    }

    /**
     * 拉取 MCP 工具卡片；失败时断开连接并返回错误列表。
     *
     * @param client 已连接的客户端
     * @return 工具卡片结果；{@code error} 非 null 表示拉取失败
     */
    private static McpDiscovery listMcpCards(McpClient client) {
        try {
            return new McpDiscovery(client, client.listTools(), null);
        } catch (java.io.IOException e) {
            disconnectQuietly(client);
            return new McpDiscovery(client, null, List.of(new Error<>(e)));
        }
    }

    /**
     * 注册 MCP 工具并把服务端资源落到本地缓存。
     *
     * @param config     服务端配置
     * @param serverId   服务端 id，可能为 null
     * @param serverName 服务端名
     * @param tag        归属 tag
     * @return 成功时只含 Ok，失败时只含 Error
     * @throws java.io.IOException 连接或拉取工具失败时向上抛出
     */
    private List<Result<String>> connectAndRegisterMcpServer(McpServerConfig config, String serverId,
            String serverName, Object tag) throws java.io.IOException {
        McpDiscovery discovery = discoverMcpClient(config, serverName);
        if (discovery.error() != null) {
            return discovery.error();
        }
        String tagStr = tag == null ? null : String.valueOf(tag);
        List<Tool> tools = registerMcpTools(discovery.client(), discovery.cards(), serverId, serverName, tagStr);

        if (serverId != null) {
            mcpServerResources.put(serverId, new McpServerResource(config, discovery.client(), tools));
        }
        return List.of(new Ok<>(serverId));
    }

    /**
     * 静默断开客户端：拉取工具失败时尽力释放连接，断开异常只记日志。
     *
     * @param client 待断开的客户端
     */
    private static void disconnectQuietly(McpClient client) {
        try {
            client.disconnect();
        } catch (java.io.IOException disconnectError) {
            com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                    "disconnect after listTools failure: " + disconnectError.getMessage());
        }
    }

    /** 把 MCP 返回的原始卡片转成 Tool 并注册；Rust 客户端再把卡片同步到 native。 */
    private List<Tool> registerMcpTools(McpClient client, List<Object> rawCards, String serverId,
            String serverName, String tagStr) {
        List<Tool> tools = new ArrayList<>();
        List<McpToolCard> cardsForRust = new ArrayList<>();
        for (Object raw : rawCards) {
            McpToolCard card = toMcpToolCard(raw);
            if (card == null || card.getName() == null || card.getName().isBlank()) {
                continue;
            }
            String compositeId = ToolMgr.generateMcpToolId(serverId, serverName, card.getName());
            card.setId(compositeId);
            card.setServerId(serverId);
            card.setServerName(serverName);
            cardsForRust.add(card);
            McpTool tool = new McpTool(client, card);
            addTool(tool, tagStr);
            tools.add(tool);
        }

        if (client instanceof com.openjiuwen.jni.JniMcpClient jniClient) {
            sinkMcpToolsToRust(jniClient, cardsForRust, tagStr);
        }
        return tools;
    }


    /** Coerce a {@code listTools()} entry into a {@link McpToolCard}, copying fields. */
    private static McpToolCard toMcpToolCard(Object raw) {
        if (raw instanceof McpToolCard card) {
            return card;
        }
        if (raw == null) {
            throw new IllegalStateException("toMcpToolCard() returned no value");
        }
        // Fallback: deserialize generic maps via JSON (JNI listTools already returns
        // McpToolCard instances, but be defensive against other client impls).
        try {
            return new com.fasterxml.jackson.databind.ObjectMapper()
                    .convertValue(raw, McpToolCard.class);
        } catch (IllegalStateException ignored) {
            throw new IllegalStateException("toMcpToolCard() returned no value");
        }
    }

    /**
     * Remove MCP servers by id/name.
     * <p>Mirrors agent-core-java's {@code removeMcpServer}; sinks to Rust in Phase 3d.
     */
    public List<Result<String>> removeMcpServer(Object serverId, Object serverName,
                                                 Object tag, TagMatchStrategy tagMatchStrategy,
                                                 boolean shouldSkipMissingTag) throws java.io.IOException {
        String sid = serverId == null ? "" : String.valueOf(serverId);
        String sname = serverName == null ? "" : String.valueOf(serverName);
        List<Result<String>> results = new ArrayList<>();
        String tagStr = tag == null ? null : String.valueOf(tag);

        // If we have a serverId match, remove that server's tools + disconnect.
        McpServerResource res = takeMcpServerResource(sid, sname);
        if (res == null) {
            if (shouldSkipMissingTag) {
                results.add(new Ok<>(sid));
            } else {
                results.add(new Error<>(new RuntimeException(
                        "MCP server not registered: id=" + sid + " name=" + sname)));
            }
            return results;
        }
        removeServerTools(res, tag, tagMatchStrategy, shouldSkipMissingTag);
        disconnectServer(res, sid);
        results.add(new Ok<>(sid));
        return results;
    }

    /**
     * 取出并移除命中的 MCP 服务端资源：先按 id，未命中再兜底按服务端名。
     *
     * @param sid   服务端 id，空串表示未指定
     * @param sname 服务端名，空串表示未指定
     * @return 命中的资源；都没命中时返回 null
     */
    private McpServerResource takeMcpServerResource(String sid, String sname) {
        McpServerResource res = sid.isEmpty() ? null : mcpServerResources.remove(sid);
        if (res != null || sname.isEmpty()) {
            return res;
        }
        // Fallback: match by serverName.
        for (var entry : mcpServerResources.entrySet()) {
            if (sname.equals(entry.getValue().config.getServerName())) {
                return mcpServerResources.remove(entry.getKey());
            }
        }
        return null;
    }

    /**
     * 移除该服务端已注册的工具。
     *
     * @param res                  服务端资源
     * @param tag                  归属 tag
     * @param tagMatchStrategy     tag 匹配策略
     * @param shouldSkipMissingTag 是否跳过缺失 tag
     */
    private void removeServerTools(McpServerResource res, Object tag, TagMatchStrategy tagMatchStrategy,
            boolean shouldSkipMissingTag) {
        for (Tool tool : res.tools) {
            if (tool.getCard() != null && tool.getCard().getId() != null) {
                removeTool(tool.getCard().getId(), tag, tagMatchStrategy, shouldSkipMissingTag);
            }
        }
    }

    /**
     * 断开服务端连接；断开失败只记日志。
     *
     * @param res 服务端资源
     * @param sid 服务端 id（日志用）
     */
    private static void disconnectServer(McpServerResource res, String sid) {
        try {
            res.client.disconnect();
        } catch (java.io.IOException disconnectError) {
            com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                    "disconnect failed for session " + sid + ": " + disconnectError.getMessage());
        }
    }

    /**
     * Refresh an MCP server's tool list.
     * <p>Mirrors agent-core-java's {@code refreshMcpServer}; sinks to Rust in Phase 3d.
     */
    /** MCP 刷新请求参数（当前实现为 no-op）。 */
    public record McpRefreshRequest(Object serverId, Object serverName, Object tag,
            TagMatchStrategy tagMatchStrategy, boolean shouldIgnoreException,
            boolean shouldSkipMissingTag) {
    }

    public List<Result<String>> refreshMcpServer(McpRefreshRequest request) {
        // For the demo path, tool lists are static within a session; a full
        // re-disconnect/re-list can be added if a server advertises
        // listChanged. Returning an empty list mirrors the original's
        // no-op-on-no-change behavior and avoids tearing down a live session.
        return Collections.emptyList();
    }

    // ANDROID_PROFILE_END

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
        return ExceptionBoundary.recover("addSysOperation",
                t -> new com.openjiuwen.core.runner.base.Error<>(
                        new RuntimeException("addSysOperation failed: " + t.getMessage())),
                () -> {
                    SysOperation instance = new SysOperation(card);
                    sysOpRegistry.put(card.getId(), instance);
                    return new com.openjiuwen.core.runner.base.Ok<>(card);
                });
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
        if (id == null) {
            throw new IllegalStateException("getSysOperation() returned no value");
        }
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
            throw new IllegalStateException("getSysOpToolCards() returned no value");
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
                if ("writeFile".equals(methodName)) {
                    Map<String, Object> content = new HashMap<>();
                    content.put("type", "string");
                    props.put("content", content);
                }
                if ("searchFiles".equals(methodName)) {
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
