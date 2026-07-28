/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp.tasks;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;

/**
 * Routes LLM {@code input_resp} back to a waiting MCP task.
 * <ul>
 *   <li>Path A: {@code afterModelCall} — assistant text JSON.</li>
 *   <li>Path B: {@code beforeToolCall} — same MCP tool name, args carry {@code input_resp}.
 *       Sets {@code _skip_tool} so {@link com.openjiuwen.core.foundation.tool.mcp.McpTool#invoke}
 *       is never entered (required because invoke runs JSON-schema validation before
 *       {@code maybeInvokeAsyncTask} Case 1; Path B args omit fields like {@code actionInfo}
 *       and would fail with {@code Missing required field} if invoke ran).</li>
 *   <li>Path C: {@code submit_mcp_input_resp} virtual tool ({@code mcp_task_id}, {@code text}).
 *       Sets {@code _skip_tool} and {@link ToolCallInputs#setToolMsg} so {@link
 *       com.openjiuwen.core.duplexagent.react.ReactLoop} can flush a TA checkpoint into shared
 *       history after {@code background_delegation_handoff}.</li>
 * </ul>
 */
public final class McpInputRespRail extends AgentRail {

    public static final String SUBMIT_MCP_INPUT_RESP_TOOL = "submit_mcp_input_resp";

    private static final ObjectMapper MAPPER = new ObjectMapper();

    @Override
    public void beforeToolCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ToolCallInputs inputs)) {
            return;
        }
        Session session = ctx.getSession();
        String sessionId = session != null ? session.getSessionId() : null;
        if (sessionId == null) {
            return;
        }
        McpPendingInputRegistry registry = McpPendingInputRegistry.getInstance();
        if (!registry.hasWaitingForSession(sessionId)) {
            return;
        }

        Map<String, Object> toolArgs = parseToolArgsMap(inputs.getToolArgs());
        if (SUBMIT_MCP_INPUT_RESP_TOOL.equals(inputs.getToolName())) {
            routeSubmitMcpInputResp(ctx, inputs, sessionId, toolArgs);
            return;
        }

        Optional<Map<String, Object>> inputRespOpt =
                McpInputRespJsonUtil.parseInputRespFromToolArgs(toolArgs);
        if (inputRespOpt.isEmpty()) {
            return;
        }

        Optional<Map<String, Object>> contentOpt =
                McpInputRespJsonUtil.tryCompletePending(inputRespOpt.get(), sessionId);
        if (contentOpt.isEmpty()) {
            return;
        }

        String mcpTaskId = McpInputRespJsonUtil.stringField(inputRespOpt.get(), "mcp_task_id");
        Map<String, Object> toolResult = new LinkedHashMap<>();
        toolResult.put("output", "已将 input_resp 送回 MCP 任务 " + mcpTaskId);
        toolResult.put("result_type", "answer");
        applySkipToolWithToolMsg(ctx, inputs, toolResult);
        Loggers.AGENT.info("[MCP-INPUT-RESP] beforeToolCall routed taskId={}, strippedInvoke=true",
                mcpTaskId);
    }

    @Override
    public void afterModelCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        Object responseObj = inputs.getResponse();
        if (!(responseObj instanceof AssistantMessage response)) {
            return;
        }

        Session session = ctx.getSession();
        String sessionId = session != null ? session.getSessionId() : null;
        if (sessionId == null) {
            return;
        }

        McpPendingInputRegistry registry = McpPendingInputRegistry.getInstance();
        if (!registry.hasWaitingForSession(sessionId)) {
            return;
        }

        Optional<Map<String, Object>> inputRespOpt =
                McpInputRespJsonUtil.parseRootInputResp(response.getContentAsString());
        if (inputRespOpt.isEmpty()) {
            return;
        }

        Optional<Map<String, Object>> contentOpt =
                McpInputRespJsonUtil.tryCompletePending(inputRespOpt.get(), sessionId);
        if (contentOpt.isEmpty()) {
            return;
        }

        String correlationId = McpInputRespJsonUtil.stringField(inputRespOpt.get(), "correlation_id");
        String mcpTaskId = McpInputRespJsonUtil.stringField(inputRespOpt.get(), "mcp_task_id");
        response.setToolCalls(null);
        Loggers.AGENT.info("[MCP-INPUT-RESP] afterModelCall routed correlationId={}, taskId={}, strippedToolCalls=true",
                correlationId, mcpTaskId);
    }

    private void routeSubmitMcpInputResp(
            AgentCallbackContext ctx,
            ToolCallInputs inputs,
            String sessionId,
            Map<String, Object> toolArgs) {
        String mcpTaskId = McpInputRespJsonUtil.stringField(toolArgs, "mcp_task_id");
        String text = McpInputRespJsonUtil.stringField(toolArgs, "text");
        if (mcpTaskId == null || text == null || text.isBlank()) {
            return;
        }
        McpPendingInputRegistry registry = McpPendingInputRegistry.getInstance();
        Optional<McpPendingInputRegistry.PendingMcpInput> pendingOpt =
                registry.findByMcpTaskId(mcpTaskId);
        if (pendingOpt.isEmpty()) {
            pendingOpt = registry.findOpenBySessionId(sessionId);
        }
        if (pendingOpt.isEmpty()) {
            return;
        }
        McpPendingInputRegistry.PendingMcpInput pending = pendingOpt.get();
        if (!sessionId.equals(pending.sessionId())) {
            return;
        }
        Map<String, Object> inputResp = new LinkedHashMap<>();
        inputResp.put("mcp_task_id", mcpTaskId);
        inputResp.put("correlation_id", pending.correlationId());
        inputResp.put("content", Map.of("text", text.trim()));
        Optional<Map<String, Object>> contentOpt =
                McpInputRespJsonUtil.tryCompletePending(inputResp, sessionId);
        if (contentOpt.isEmpty()) {
            return;
        }
        Map<String, Object> toolResult = new LinkedHashMap<>();
        toolResult.put("output", "已将用户回复送回 MCP 任务 " + mcpTaskId);
        toolResult.put("result_type", "answer");
        applySkipToolWithToolMsg(ctx, inputs, toolResult);
        Loggers.AGENT.info("[MCP-INPUT-RESP] Path C routed taskId={}, correlationId={}",
                mcpTaskId, pending.correlationId());
    }

    /**
     * Skip real tool invoke and expose a {@link ToolMessage} so UA-atomic ReactLoop can
     * {@code commitTaPair} after force-finish (resume few-shot: A(tool_calls) → T → A).
     */
    private static void applySkipToolWithToolMsg(
            AgentCallbackContext ctx,
            ToolCallInputs inputs,
            Map<String, Object> toolResult) {
        inputs.setToolResult(toolResult);
        ctx.getExtra().put("_skip_tool", true);
        Object output = toolResult.get("output");
        ToolCall toolCall = inputs.getToolCall();
        if (toolCall == null || toolCall.getId() == null || toolCall.getId().isBlank()) {
            return;
        }
        inputs.setToolMsg(ToolMessage.builder()
                .toolCallId(toolCall.getId())
                .content(output != null ? String.valueOf(output) : "")
                .build());
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseToolArgsMap(Object toolArgs) {
        if (toolArgs instanceof Map<?, ?> map) {
            Map<String, Object> result = new LinkedHashMap<>();
            map.forEach((key, value) -> result.put(String.valueOf(key), value));
            return result;
        }
        if (toolArgs instanceof String s && !s.isBlank()) {
            try {
                Map<String, Object> parsed = MAPPER.readValue(s, new TypeReference<>() {});
                return parsed != null ? parsed : Map.of();
            } catch (Exception ignored) {
                return Map.of();
            }
        }
        return Map.of();
    }
}
