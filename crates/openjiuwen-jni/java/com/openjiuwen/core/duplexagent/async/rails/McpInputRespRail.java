/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.rails;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskOperations;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskPromptConfig;
import com.openjiuwen.core.duplexagent.async.input.McpPendingInputSnapshot;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.DuplexAbilityManager;
import com.openjiuwen.core.duplexagent.DuplexDelegationSession;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.async.runner.McpAsyncTaskPromptBuilder;
import com.openjiuwen.core.duplexagent.async.input.McpInputRespJsonUtil;
import com.openjiuwen.core.duplexagent.async.input.McpPendingInputRegistry;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridge;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridgeRegistry;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.tool.mcp.task.McpElicitSupport;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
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
 *   <li>Delegate session: injects resume hint on first model call when pending input exists.</li>
 *   <li>Delegate session Path C: re-registers A2A handoff after successful input resume.</li>
 * </ul>
 */
public final class McpInputRespRail extends AgentRail {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    public McpInputRespRail() {
        setPriority(12);
    }

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        if (ReactLoop.isBackgroundCompletionRound()) {
            return;
        }
        AgentSessionApi session = asAgentSession(ctx);
        if (session == null) {
            return;
        }
        String sessionId = session.getSessionId();
        if (sessionId == null || !isDelegateSession(sessionId)) {
            return;
        }
        McpPendingInputRegistry registry = McpPendingInputRegistry.getInstance();
        if (!registry.hasWaitingForSession(sessionId)) {
            return;
        }
        if (ctx.getExtra() != null
                && Boolean.TRUE.equals(ctx.getExtra().get(McpAsyncTaskContracts.MCP_RESUME_HINT_INJECTED))) {
            return;
        }
        Object iterationObj = ctx.getExtra() != null ? ctx.getExtra().get("llm_iteration") : null;
        int iteration = iterationObj instanceof Number number ? number.intValue() : 1;
        if (iteration != 1) {
            return;
        }
        Optional<McpPendingInputSnapshot> snapshotOpt = buildSnapshot(registry, sessionId);
        if (snapshotOpt.isEmpty()) {
            return;
        }
        McpPendingInputSnapshot snapshot = snapshotOpt.get();
        String hint = McpAsyncTaskPromptBuilder.buildDelegateResumeHint(resolvePromptConfig(ctx), snapshot);
        if (!(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        List<Object> messages = new ArrayList<>(inputs.getMessages() != null ? inputs.getMessages() : List.of());
        messages.add(new SystemMessage(hint));
        inputs.setMessages(messages);
        if (ctx.getExtra() != null) {
            ctx.getExtra().put(McpAsyncTaskContracts.MCP_RESUME_HINT_INJECTED, true);
        }
        Loggers.AGENT.info(
                "[MCP-RESUME-HINT] injected sessionId={}, mcpTaskId={}, correlationId={}",
                sessionId,
                snapshot.mcpTaskId(),
                snapshot.correlationId());
    }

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
        if (McpAsyncTaskContracts.SUBMIT_MCP_INPUT_RESP_TOOL.equals(inputs.getToolName())) {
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
    public void afterToolCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ToolCallInputs inputs)) {
            return;
        }
        if (!McpAsyncTaskContracts.SUBMIT_MCP_INPUT_RESP_TOOL.equals(inputs.getToolName())) {
            return;
        }
        AgentSessionApi session = asAgentSession(ctx);
        if (session == null || !isDelegateSession(session.getSessionId())) {
            return;
        }
        Object result = inputs.getToolResult();
        if (!(result instanceof Map<?, ?> resultMap)) {
            return;
        }
        Map<String, Object> normalized = stringifyKeys(resultMap);
        String output = stringOrNull(normalized.get("output"));
        if (output == null || !output.contains("已将用户回复送回 MCP 任务")) {
            return;
        }
        String mcpTaskId = McpInputRespJsonUtil.stringField(parseToolArgsMap(inputs.getToolArgs()), "mcp_task_id");
        if (mcpTaskId == null) {
            return;
        }
        String a2aTaskId = DeferredA2aHandoffSettle.currentA2aTaskId();
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return;
        }
        DeferredA2aHandoffSettle.register(a2aTaskId);
        refreshDelegationBridgeA2aTaskId(mcpTaskId, session.getSessionId(), a2aTaskId);
        McpAsyncTaskOperations.refreshDelegationA2aTaskId(mcpTaskId, a2aTaskId);
        Map<String, Object> handoff = new LinkedHashMap<>(DuplexDelegationSession.handoffForceFinishResult());
        handoff.put("output", "已提交用户选择，任务继续执行中。");
        handoff.put("_force_finish", true);
        ctx.requestForceFinish(handoff);
        Loggers.AGENT.info(
                "[MCP-RESUME-A2A-HANDOFF] registered deferred settle a2aTaskId={}, mcpTaskId={}",
                a2aTaskId,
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

    private static Optional<McpPendingInputSnapshot> buildSnapshot(
            McpPendingInputRegistry registry,
            String sessionId) {
        return registry.findOpenBySessionId(sessionId).map(pending -> {
            Map<String, Object> schema = McpElicitSupport.requestedSchema(pending.elicit());
            String exampleContent = McpInputRespJsonUtil.buildExampleContentJson(schema);
            return new McpPendingInputSnapshot(
                    pending.mcpTaskId(),
                    pending.correlationId(),
                    exampleContent);
        });
    }

    private static McpAsyncTaskPromptConfig resolvePromptConfig(AgentCallbackContext ctx) {
        Object agent = ctx.getAgent();
        if (agent instanceof DuplexHostAgent host
                && host.getAbilityManager() instanceof DuplexAbilityManager manager) {
            return manager.getMcpAsyncTaskPromptConfig();
        }
        return McpAsyncTaskPromptConfig.DEFAULT;
    }

    private static void refreshDelegationBridgeA2aTaskId(
            String mcpTaskId,
            String delegateSessionId,
            String a2aTaskId) {
        AsyncDelegationBridge existing = AsyncDelegationBridgeRegistry.getByMcpTaskId(mcpTaskId);
        if (existing == null) {
            existing = AsyncDelegationBridgeRegistry.getByDelegateSessionId(delegateSessionId);
        }
        if (existing == null) {
            return;
        }
        AsyncDelegationBridgeRegistry.register(AsyncDelegationBridge.builder()
                .saSessionId(existing.getSaSessionId())
                .delegateSessionId(existing.getDelegateSessionId())
                .remoteAgentId(existing.getRemoteAgentId())
                .a2aTaskId(a2aTaskId)
                .mcpTaskId(mcpTaskId)
                .delegateCallId(existing.getDelegateCallId())
                .build());
    }

    private static boolean isDelegateSession(String sessionId) {
        return sessionId != null && sessionId.contains(PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX);
    }

    private static AgentSessionApi asAgentSession(AgentCallbackContext ctx) {
        if (ctx.getSession() instanceof AgentSessionApi agentSession) {
            return agentSession;
        }
        return null;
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

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new LinkedHashMap<>();
        map.forEach((key, value) -> result.put(String.valueOf(key), value));
        return result;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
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
