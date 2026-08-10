/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.jni.JniDuplexReActAgent;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Tool schema + execute bridge: double-writes {@link ToolCard} adds to rust and
 * routes {@code execute}/{@code executeSingleToolCall} via JNI when live.
 */
final class BridgingDuplexAbilityManager extends DuplexAbilityManager {

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private volatile JniDuplexReActAgent jniAgent;

    void setJniAgentSink(JniDuplexReActAgent jniAgent) {
        this.jniAgent = jniAgent;
    }

    @Override
    public List<AbilityManager.ToolExecutionEntry> execute(
            AgentCallbackContext ctx,
            Object toolCall,
            Session session,
            String tag) {
        JniDuplexReActAgent sink = this.jniAgent;
        if (sink != null) {
            List<AbilityManager.ToolExecutionEntry> viaRust =
                    tryExecuteViaRust(sink, toolCall, session, tag);
            if (viaRust != null) {
                return viaRust;
            }
        }
        return super.execute(ctx, toolCall, session, tag);
    }

    @Override
    public AbilityManager.ToolExecutionEntry executeSingleToolCall(
            ToolCall toolCall, Session session, String tag) {
        return executeSingleToolCall(toolCall, session, tag, null);
    }

    @Override
    public AbilityManager.ToolExecutionEntry executeSingleToolCall(
            ToolCall toolCall,
            Session session,
            String tag,
            AgentCallbackContext ctx) {
        JniDuplexReActAgent sink = this.jniAgent;
        if (sink != null && toolCall != null) {
            List<AbilityManager.ToolExecutionEntry> viaRust =
                    tryExecuteViaRust(sink, toolCall, session, tag);
            if (viaRust != null && !viaRust.isEmpty()) {
                return viaRust.get(0);
            }
        }
        return super.executeSingleToolCall(toolCall, session, tag, ctx);
    }

    private List<AbilityManager.ToolExecutionEntry> tryExecuteViaRust(
            JniDuplexReActAgent sink,
            Object toolCall,
            Session session,
            String tag) {
        try {
            List<AbilityManager.ToolExecutionEntry> viaRust =
                    executeViaRust(sink, toolCall, session, tag);
            if (viaRust != null) {
                return viaRust;
            }
            if (!DuplexReActAgent.isJavaLegacyFallbackEnabled(true)) {
                throw ErrorHelper.buildError(
                        StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg",
                        "rust executeTools failed; java-legacy ability execute disabled. "
                                + "Set -Dopenjiuwen.duplex.java_legacy=true to allow.");
            }
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=ability_execute "
                            + "reason=executeTools_failed_or_unparseable tag={}",
                    tag);
            return null;
        } catch (BaseError e) {
            throw e;
        } catch (RuntimeException e) {
            if (!DuplexReActAgent.isJavaLegacyFallbackEnabled(true)) {
                throw ErrorHelper.buildError(
                        StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg",
                        "rust executeTools failed: " + e.getMessage());
            }
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=ability_execute "
                            + "reason=executeTools_exception:{} tag={}",
                    e.getMessage(), tag);
            return null;
        }
    }

    private static List<AbilityManager.ToolExecutionEntry> executeViaRust(
            JniDuplexReActAgent sink,
            Object toolCall,
            Session session,
            String tag) {
        List<ToolCall> toolCalls = collectToolCalls(toolCall);
        if (toolCalls.isEmpty()) {
            return List.of();
        }
        Map<String, Object> request = new LinkedHashMap<>();
        request.put("tool_calls", toolCalls);
        if (session != null && session.getSessionId() != null) {
            request.put("session_id", session.getSessionId());
        }
        if (tag != null) {
            request.put("tag", tag);
        }
        Loggers.AGENT.info(
                "[duplex-runtime] runtime=rust op=ability_execute_tools tool_calls={} tag={}",
                toolCalls.size(), tag);
        String resultJson = sink.executeTools(GSON.toJson(request));
        return hydrateToolExecutionEntries(resultJson);
    }

    private static List<ToolCall> collectToolCalls(Object toolCall) {
        List<ToolCall> result = new ArrayList<>();
        if (toolCall instanceof List<?> list) {
            for (Object item : list) {
                if (item instanceof ToolCall tc) {
                    result.add(tc);
                }
            }
        } else if (toolCall instanceof ToolCall tc) {
            result.add(tc);
        }
        return result;
    }

    /**
     * Parse rust {@code executeTools} JSON array into Java entries.
     * Returns {@code null} when the payload is an error envelope or unusable.
     */
    static List<AbilityManager.ToolExecutionEntry> hydrateToolExecutionEntries(String resultJson) {
        if (resultJson == null || resultJson.isBlank()) {
            return null;
        }
        JsonElement root;
        try {
            root = JsonParser.parseString(resultJson);
        } catch (RuntimeException e) {
            return null;
        }
        if (root.isJsonObject()) {
            JsonObject obj = root.getAsJsonObject();
            if (obj.has("result_type")
                    && "error".equals(String.valueOf(obj.get("result_type").getAsString()))) {
                return null;
            }
            if (obj.has("code") && obj.has("message")) {
                return null;
            }
        }
        if (!root.isJsonArray()) {
            return null;
        }
        JsonArray arr = root.getAsJsonArray();
        List<AbilityManager.ToolExecutionEntry> entries = new ArrayList<>(arr.size());
        for (JsonElement el : arr) {
            if (!el.isJsonObject()) {
                continue;
            }
            JsonObject entry = el.getAsJsonObject();
            Object result = entry.has("result") && !entry.get("result").isJsonNull()
                    ? GSON.fromJson(entry.get("result"), Object.class)
                    : null;
            ToolMessage toolMessage = null;
            if (entry.has("tool_message") && entry.get("tool_message").isJsonObject()) {
                JsonObject tmObj = entry.getAsJsonObject("tool_message");
                toolMessage = new ToolMessage();
                if (tmObj.has("role") && !tmObj.get("role").isJsonNull()) {
                    toolMessage.setRole(tmObj.get("role").getAsString());
                } else {
                    toolMessage.setRole("tool");
                }
                if (tmObj.has("content") && !tmObj.get("content").isJsonNull()) {
                    toolMessage.setContent(GSON.fromJson(tmObj.get("content"), Object.class));
                }
                String toolCallId = null;
                if (tmObj.has("tool_call_id") && !tmObj.get("tool_call_id").isJsonNull()) {
                    toolCallId = tmObj.get("tool_call_id").getAsString();
                } else if (tmObj.has("toolCallId") && !tmObj.get("toolCallId").isJsonNull()) {
                    toolCallId = tmObj.get("toolCallId").getAsString();
                }
                if (toolCallId != null) {
                    toolMessage.setToolCallId(toolCallId);
                }
                if (tmObj.has("name") && !tmObj.get("name").isJsonNull()) {
                    toolMessage.setName(tmObj.get("name").getAsString());
                }
            }
            entries.add(new AbilityManager.ToolExecutionEntry(result, toolMessage));
        }
        return entries;
    }

    @Override
    public AbilityManager.AddAbilityResult add(Object ability) {
        AbilityManager.AddAbilityResult result = super.add(ability);
        JniDuplexReActAgent sink = this.jniAgent;
        if (sink == null) {
            return result;
        }
        if (ability instanceof ToolCard tc) {
            forwardCard(sink, tc);
        } else if (ability instanceof com.openjiuwen.core.singleagent.schema.AgentCard agentCard) {
            // Schema for rust LLM tool list (execute still uses resourceMgr LocalFunction).
            forwardAgentCard(sink, agentCard);
        } else if (ability instanceof McpServerConfig mcpConfig) {
            forwardMcpServerCards(sink, mcpConfig);
        } else if (ability instanceof List<?> list) {
            for (Object item : list) {
                if (item instanceof ToolCard tc) {
                    forwardCard(sink, tc);
                } else if (item instanceof com.openjiuwen.core.singleagent.schema.AgentCard agentCard) {
                    forwardAgentCard(sink, agentCard);
                }
            }
        }
        return result;
    }

    private void forwardAgentCard(
            JniDuplexReActAgent sink,
            com.openjiuwen.core.singleagent.schema.AgentCard agentCard) {
        String agentId = agentCard.getId() != null && !agentCard.getId().isBlank()
                ? agentCard.getId()
                : agentCard.getName();
        String name = agentCard.getName() != null && !agentCard.getName().isBlank()
                ? agentCard.getName()
                : agentId;
        // Match AbilityManager.sinkAgentAbilityToRust card id so rust
        // Ability::Tool dispatch resolves the LocalFunction in resourceMgr.
        forwardCard(
                sink,
                ToolCard.builder()
                        .id("agent_ability_" + agentId)
                        .name(name)
                        .description(agentCard.getDescription() != null ? agentCard.getDescription() : "")
                        .inputParams(agentCard.getInputParamsAsMap())
                        .build());
    }

    private void forwardMcpServerCards(JniDuplexReActAgent sink, McpServerConfig mcpConfig) {
        try {
            Object mcpTools = Runner.resourceMgr().getMcpTool(
                    null,
                    mcpConfig.getServerId(),
                    mcpConfig.getServerName(),
                    null,
                    TagMatchStrategy.ALL,
                    true
            );
            if (mcpTools instanceof List<?> toolList) {
                for (Object toolObj : toolList) {
                    if (toolObj instanceof Tool tool && tool.getCard() != null) {
                        forwardCard(sink, tool.getCard());
                    }
                }
            } else if (mcpTools instanceof Tool tool && tool.getCard() != null) {
                forwardCard(sink, tool.getCard());
            }
        } catch (Throwable t) {
            Loggers.AGENT.warning("addTool (rust schema bridge, MCP expansion) failed for server "
                    + mcpConfig.getServerName() + ": " + t);
        }
    }

    private void forwardCard(JniDuplexReActAgent sink, ToolCard tc) {
        try {
            String cardJson = GSON.toJson(Map.of(
                    "id", tc.getId() != null ? tc.getId() : "",
                    "name", tc.getName() != null ? tc.getName() : "",
                    "description", tc.getDescription() != null ? tc.getDescription() : "",
                    "input_params", tc.getInputParams() != null ? tc.getInputParams() : Map.of()
            ));
            sink.addTool(cardJson);
        } catch (Throwable t) {
            Loggers.AGENT.warning("addTool (rust schema bridge) failed for tool "
                    + tc.getName() + ": " + t);
        }
    }
}
