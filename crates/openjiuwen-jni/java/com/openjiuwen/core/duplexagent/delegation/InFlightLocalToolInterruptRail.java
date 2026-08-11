/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.schema.ReactRoundContext;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.ControllerAgent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationHandoff;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;

/**
 * Closes a local MCP / ability tool call that was already synthetic-placeholder'd when a newer
 * user turn arrived.
 * <p>
 * Opens DA U*d with the real mid-flight tool payload so the background React can produce A*d;
 * force-finishes the superseded host with {@code background_delegation_handoff} so A2A does
 * <em>not</em> settle from the raw tool body. The waiting A2A task is settled later when U*d
 * finishes ({@link DeferredA2aHandoffSettle}) using that A*d {@code result_type}.
 * <p>
 * Worker DAs should register via {@link com.openjiuwen.core.duplexagent.DuplexDelegationRails#forWorker()}.
 */
public final class InFlightLocalToolInterruptRail extends AgentRail {

    public InFlightLocalToolInterruptRail() {
        setPriority(21);
    }

    @Override
    public void beforeToolCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ToolCallInputs inputs)) {
            return;
        }
        String toolName = inputs.getToolName();
        if (isRemoteAgentTool(toolName) || ReactRoundContext.isBackgroundCompletionRound()) {
            return;
        }
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        if (session == null) {
            return;
        }
        String callId = resolveCallId(inputs);
        if (callId == null) {
            return;
        }
        InFlightDelegationRegistry.register(session, InFlightDelegation.builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(InFlightDelegationToolCallFilter.extractQueryFromToolArgs(inputs.getToolArgs()))
                .hostTaskId(ReactRoundContext.currentHostTaskId())
                .uaTurnSeq(ReactRoundContext.currentHostUaTurnSeq())
                .placeholderCommitted(false)
                .build());
    }

    @Override
    public void afterToolCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ToolCallInputs inputs)) {
            return;
        }
        String toolName = inputs.getToolName();
        if (isRemoteAgentTool(toolName)) {
            return;
        }
        if (ReactRoundContext.isBackgroundCompletionRound()) {
            return;
        }
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        if (session == null) {
            return;
        }

        String callId = resolveCallId(inputs);
        if (callId == null) {
            return;
        }

        InFlightDelegation delegation = InFlightDelegationRegistry.get(session, callId);
        boolean hadPlaceholder = delegation != null && delegation.isPlaceholderCommitted();
        if (!hadPlaceholder) {
            hadPlaceholder = hasCommittedSyntheticPlaceholder(ctx, callId);
            if (hadPlaceholder) {
                InFlightDelegationRegistry.markPlaceholderCommitted(session, callId);
                delegation = InFlightDelegationRegistry.get(session, callId);
            }
        }
        if (!hadPlaceholder) {
            // Tool finished before any barge placeholder: stash real T for a later barge
            // (UA-atomic staging may not have flushed it into the shared buffer yet) and drop
            // the "still in flight" registry row so we never synthesize "仍在后台".
            ToolMessage completed = resolveCompletedToolMessage(inputs, callId);
            if (completed != null) {
                InFlightCompletedToolStore.putTool(session.getSessionId(), completed);
            }
            InFlightDelegationRegistry.complete(session, callId);
            return;
        }

        InFlightDelegation effective = resolveEffectiveDelegation(delegation, callId, toolName, inputs);
        Object toolResult = inputs.getToolResult();
        if (toolResult == null && inputs.getToolMsg() != null) {
            toolResult = inputs.getToolMsg().getContent();
        }
        Map<String, Object> normalized = normalizeLocalToolResult(toolResult);
        if (BackgroundDelegationEventPublisher.isEnabled(resolveControllerConfig(ctx))) {
            dispatchBackgroundCompletion(ctx, session, effective, normalized);
        } else {
            InFlightDelegationRegistry.complete(session, callId);
            suppressToolResultAndForceFinish(ctx);
            Loggers.AGENT.info(
                    "Local in-flight tool closed with non-settling handoff (no U*) callId={}, toolName={}",
                    callId,
                    toolName);
        }
    }

    private static void dispatchBackgroundCompletion(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            InFlightDelegation delegation,
            Map<String, Object> normalized) {
        String a2aTaskId = resolveA2aTaskId(session);
        if (a2aTaskId != null && !a2aTaskId.isBlank()) {
            DeferredA2aHandoffSettle.register(a2aTaskId);
        } else {
            Loggers.AGENT.error(
                    "Dispatched local U*d after placeholder but resolveA2aTaskId returned null; "
                            + "deferred settle cannot bind callId={}, toolName={}, hostTaskId={}",
                    delegation.getCallId(),
                    delegation.getToolName(),
                    delegation.getHostTaskId());
        }
        BackgroundDelegationCompletionPayload payload = BackgroundDelegationCompletionPayload.builder()
                .callId(delegation.getCallId())
                .toolName(delegation.getToolName())
                .userQuery(delegation.getUserQuery())
                .hostTaskId(delegation.getHostTaskId())
                .a2aTaskId(a2aTaskId)
                .toolResult(normalized)
                .resultType(stringOrNull(normalized.get("result_type")))
                .hadPlaceholder(true)
                .build();
        BackgroundDelegationEventPublisher.publish(ctx.getAgent(), session, payload);
        InFlightDelegationRegistry.complete(session, delegation.getCallId());
        // Host quit without inventing A2A terminal from the mid-flight tool; U*d A*d settles later.
        suppressToolResultAndForceFinish(ctx);
        Loggers.AGENT.info(
                "Dispatched local U*d after placeholder; A2A handoff pending settle callId={}, "
                        + "toolName={}, a2aTaskId={}",
                delegation.getCallId(),
                delegation.getToolName(),
                a2aTaskId);
    }

    /**
     * Encode mid-flight tool payload for U*d query text only. Never used directly as A2A settle.
     */
    private static Map<String, Object> normalizeLocalToolResult(Object toolResult) {
        Map<String, Object> normalized = new LinkedHashMap<>();
        if (toolResult instanceof Map<?, ?> resultMap) {
            resultMap.forEach((key, value) -> normalized.put(String.valueOf(key), value));
            if (!normalized.containsKey("output") && normalized.get("response") == null) {
                normalized.put("output", String.valueOf(toolResult));
            }
            return normalized;
        }
        normalized.put("output", toolResult != null ? String.valueOf(toolResult) : "");
        return normalized;
    }

    private static InFlightDelegation resolveEffectiveDelegation(
            InFlightDelegation delegation,
            String callId,
            String toolName,
            ToolCallInputs inputs) {
        if (delegation != null) {
            if (delegation.isPlaceholderCommitted()) {
                return delegation;
            }
            return delegation.withPlaceholderCommitted(true);
        }
        String userQuery = InFlightDelegationToolCallFilter.extractQueryFromToolArgs(inputs.getToolArgs());
        String hostTaskId = ReactRoundContext.currentHostTaskId();
        return InFlightDelegation.builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(userQuery)
                .hostTaskId(hostTaskId)
                .uaTurnSeq(ReactRoundContext.currentHostUaTurnSeq())
                .placeholderCommitted(true)
                .build();
    }

    private static String resolveCallId(ToolCallInputs inputs) {
        if (inputs.getToolCall() != null && inputs.getToolCall().getId() != null) {
            return inputs.getToolCall().getId();
        }
        if (inputs.getToolMsg() != null) {
            return inputs.getToolMsg().getToolCallId();
        }
        return null;
    }

    private static ToolMessage resolveCompletedToolMessage(ToolCallInputs inputs, String callId) {
        if (inputs.getToolMsg() != null) {
            return inputs.getToolMsg();
        }
        Object toolResult = inputs.getToolResult();
        if (toolResult == null || callId == null) {
            return null;
        }
        String content = toolResult instanceof String
                ? (String) toolResult
                : String.valueOf(toolResult);
        return ToolMessage.builder()
                .toolCallId(callId)
                .content(content)
                .build();
    }

    private static boolean hasCommittedSyntheticPlaceholder(AgentCallbackContext ctx, String callId) {
        ModelContext modelContext = ctx.getContext();
        if (modelContext == null || callId == null) {
            return false;
        }
        List<BaseMessage> messages = modelContext.getMessages();
        if (messages == null) {
            return false;
        }
        for (BaseMessage message : messages) {
            if (!(message instanceof ToolMessage toolMessage)) {
                continue;
            }
            if (!callId.equals(toolMessage.getToolCallId())) {
                continue;
            }
            Map<String, Object> metadata = toolMessage.getMetadata();
            if (metadata == null) {
                continue;
            }
            if (Boolean.TRUE.equals(metadata.get(InFlightDelegationKeys.METADATA_SYNTHETIC))
                    && Boolean.TRUE.equals(metadata.get(InFlightDelegationKeys.METADATA_IN_FLIGHT))) {
                return true;
            }
        }
        return false;
    }

    private static void suppressToolResultAndForceFinish(AgentCallbackContext ctx) {
        if (ctx.getInputs() instanceof ToolCallInputs inputs) {
            inputs.setToolMsg(null);
            inputs.setToolResult(null);
        }
        ctx.getExtra().put(InFlightDelegationKeys.SUPPRESS_TOOL_RESULT, true);
        Map<String, Object> finish = new LinkedHashMap<>(
                BackgroundDelegationHandoff.forceFinishResult());
        finish.put("_force_finish", true);
        ctx.requestForceFinish(finish);
    }

    private static ControllerConfig resolveControllerConfig(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getAgent() == null) {
            return null;
        }
        if (ctx.getAgent() instanceof DuplexHostAgent host) {
            DuplexControllerApi controller = host.getDuplexController();
            return controller != null ? controller.getConfig() : null;
        }
        if (ctx.getAgent() instanceof ControllerAgent controllerAgent) {
            Controller controller = controllerAgent.getController();
            return controller != null ? controller.getConfig() : null;
        }
        return null;
    }

    private static String resolveA2aTaskId(AgentSessionApi session) {
        String fromHost = null;
        String hostTaskId = ReactRoundContext.currentHostTaskId();
        if (session != null && hostTaskId != null) {
            Object raw = session.getState(InFlightDelegationKeys.STATE_HOST_A2A_TASK_MAP);
            if (raw instanceof Map<?, ?> map) {
                Object value = map.get(hostTaskId);
                if (value != null && !String.valueOf(value).isBlank()) {
                    fromHost = String.valueOf(value);
                }
            }
        }
        if (fromHost != null) {
            return fromHost;
        }
        return DeferredA2aHandoffSettle.currentA2aTaskId();
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value);
        return text.isBlank() ? null : text;
    }

    private static boolean isRemoteAgentTool(String toolName) {
        return toolName != null && toolName.endsWith("-agent");
    }
}
