/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.schema.ReactRoundContext;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent;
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
import com.openjiuwen.core.duplexagent.schema.GatedToolCallKeys;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;

/**
 * Remote A2A delegation rail: stable delegate {@code conversation_id}, pending on
 * {@code input_required}, same-DA re-dispatch releases live in-flight tracking, and
 * placeholder / background completion for overlapped user turns.
 * <p>
 * Host agents should register via {@link com.openjiuwen.core.duplexagent.DuplexDelegationRails#forHost()}.
 */
public class RemoteAgentDelegationRail extends AgentRail {

    public RemoteAgentDelegationRail() {
        setPriority(22);
    }

    @Override
    public void beforeToolCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ToolCallInputs inputs)) {
            return;
        }
        String toolName = inputs.getToolName();
        if (!isRemoteAgentTool(toolName)) {
            return;
        }
        AgentSessionApi session = asAgentSession(ctx);
        if (session == null) {
            return;
        }

        if (ReactRoundContext.isBackgroundCompletionRound()) {
            applyBackgroundRemoteDelegationArgs(session, toolName, inputs);
            return;
        }

        Map<String, Object> args = DelegationToolArgsUtil.parseArgs(inputs.getToolArgs());
        args.remove(PendingRemoteDelegationKeys.RESUME_ARG);

        String childConversationId =
                PendingRemoteDelegation.buildChildConversationId(session.getSessionId(), toolName);
        args.put("conversation_id", childConversationId);

        String callId = resolveCallId(inputs.getToolCall());
        InFlightDelegation continuing = callId != null
                ? InFlightDelegationRegistry.get(session, callId)
                : null;
        boolean continuingAfterPlaceholder =
                continuing != null && continuing.isPlaceholderCommitted();
        // Rust placeholder may have marked the call before Java beforeTool; do not
        // clobber placeholderCommitted=true with a fresh JVM register(false).
        if (!continuingAfterPlaceholder && callId != null) {
            try {
                continuingAfterPlaceholder = com.openjiuwen.jni.JniAgentSessionApi
                        .nativeHadPlaceholder(session.getSessionId(), callId);
            } catch (Throwable ignored) {
                // Native bridge unavailable — fall back to JVM registry only.
            }
        }
        // Release *other* same-agent live rows. Always keep this callId: Rust
        // preregisterInFlight (first-A) already persisted the current call into
        // session state, so keepCallId=null would nativeMarkSuperseded the call
        // about to run (gold Java has no preregister, so listLiveOpen is empty).
        abandonOtherLiveForAgent(session, toolName, callId);

        // From mcp_tasks main: preserve / clear cross-agent pending. PR22: do not inject
        // task_id for same-agent navi resume — reuse sticky conversation_id only.
        PendingRemoteDelegation pending = PendingRemoteDelegationStore.get(session);
        if (pending != null && !toolName.equalsIgnoreCase(pending.getRemoteAgentId())) {
            cancelRemoteTaskQuietly(pending);
            PendingRemoteDelegationStore.clear(session);
            pending = null;
        }
        if (pending != null && toolName.equalsIgnoreCase(pending.getRemoteAgentId())) {
            if (pending.getChildConversationId() != null && !pending.getChildConversationId().isBlank()) {
                args.put("conversation_id", pending.getChildConversationId());
            }
        }

        rememberActiveChildConversation(session, args.get("conversation_id"));
        inputs.setToolArgs(DelegationToolArgsUtil.toJson(args));
        registerInFlightDelegation(session, toolName, args, inputs.getToolCall(), continuingAfterPlaceholder);
    }

    /**
     * Same-agent live entries other than {@code keepCallId} are released so a new dispatch can run.
     * The call being handed off after T*A* must not clear its own placeholder registry row.
     */
    private static void abandonOtherLiveForAgent(
            AgentSessionApi session, String toolName, String keepCallId) {
        for (InFlightDelegation delegation : InFlightDelegationRegistry.listLiveOpenForAgent(session, toolName)) {
            if (keepCallId != null && keepCallId.equals(delegation.getCallId())) {
                continue;
            }
            // Mark superseded BEFORE complete(): U1 afterTool often sees
            // delegation=null (this wipe) and must still treat the call as
            // hadPlaceholder (dispatchBackgroundU*) via abandoned_call_ids.
            // Dual-write Rust store so cooperative finish in the rust React
            // loop also sees the barge.
            java.util.Set<String> abandoned = java.util.Set.of(delegation.getCallId());
            SupersededHostTaskStore.mark(session, delegation.getHostTaskId(), abandoned);
            try {
                com.openjiuwen.jni.JniAgentSessionApi.nativeMarkSuperseded(
                        session.getSessionId(),
                        delegation.getHostTaskId(),
                        delegation.getCallId());
            } catch (Throwable t) {
                Loggers.AGENT.warning(
                        "nativeMarkSuperseded failed callId={}: {}",
                        delegation.getCallId(),
                        t.getMessage());
            }
            Loggers.AGENT.info(
                    "[BARGE-ATTR] abandonOtherLive markSuperseded callId={} toolName={} "
                            + "hostTaskId={} sessionId={}",
                    delegation.getCallId(),
                    toolName,
                    delegation.getHostTaskId(),
                    session.getSessionId());
            InFlightDelegationRegistry.complete(session, delegation.getCallId());
        }
    }

    private static void applyBackgroundRemoteDelegationArgs(
            AgentSessionApi session,
            String toolName,
            ToolCallInputs inputs) {
        Map<String, Object> args = DelegationToolArgsUtil.parseArgs(inputs.getToolArgs());
        String childConversationId =
                PendingRemoteDelegation.buildChildConversationId(session.getSessionId(), toolName);
        args.put("conversation_id", childConversationId);
        inputs.setToolArgs(DelegationToolArgsUtil.toJson(args));
    }

    @Override
    public void afterToolCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ToolCallInputs inputs)) {
            return;
        }
        String toolName = inputs.getToolName();
        if (!isRemoteAgentTool(toolName)) {
            return;
        }
        if (ReactRoundContext.isBackgroundCompletionRound()) {
            return;
        }
        AgentSessionApi session = asAgentSession(ctx);
        if (session == null) {
            Loggers.AGENT.info(
                    "[BARGE-ATTR] afterTool miss reason=session_null toolName={}",
                    toolName);
            return;
        }
        boolean resumeCall = ctx.getExtra() != null
                && Boolean.TRUE.equals(ctx.getExtra().remove(PendingRemoteDelegationKeys.RESUME_CALL_EXTRA));

        String callId = resolveCallId(inputs.getToolCall());
        if (callId == null && inputs.getToolMsg() != null) {
            callId = inputs.getToolMsg().getToolCallId();
        }
        InFlightDelegation delegation = callId != null ? InFlightDelegationRegistry.get(session, callId) : null;
        boolean hadPlaceholder = delegation != null && delegation.isPlaceholderCommitted();
        if (!hadPlaceholder) {
            hadPlaceholder = hasCommittedSyntheticPlaceholder(ctx, callId);
            if (hadPlaceholder && callId != null) {
                InFlightDelegationRegistry.markPlaceholderCommitted(session, callId);
                delegation = InFlightDelegationRegistry.get(session, callId);
            }
        }
        // Dual-store: Rust placeholder / supersede is authoritative for JNI.
        // Query natives so afterTool still opens U* → 后台委派·汇总.
        if (!hadPlaceholder && callId != null) {
            boolean rustHad = false;
            boolean abandoned = SupersededHostTaskStore.isAbandonedCall(session, callId)
                    || (delegation != null
                            && SupersededHostTaskStore.isHostSuperseded(
                                    session, delegation.getHostTaskId()));
            try {
                rustHad = com.openjiuwen.jni.JniAgentSessionApi
                        .nativeHadPlaceholder(session.getSessionId(), callId);
                abandoned = abandoned
                        || com.openjiuwen.jni.JniAgentSessionApi
                                .nativeIsAbandonedCall(session.getSessionId(), callId);
                if (!abandoned && delegation != null && delegation.getHostTaskId() != null) {
                    abandoned = com.openjiuwen.jni.JniAgentSessionApi.nativeIsHostSuperseded(
                            session.getSessionId(), delegation.getHostTaskId());
                }
            } catch (Throwable ignored) {
                // Native bridge unavailable — JVM stores only.
            }
            if (rustHad || abandoned) {
                hadPlaceholder = true;
                if (delegation != null) {
                    InFlightDelegationRegistry.markPlaceholderCommitted(session, callId);
                }
                Loggers.AGENT.info(
                        "[BARGE-ATTR] afterTool hadPlaceholder=true reason={} "
                                + "callId={} toolName={}",
                        rustHad ? "rust_placeholder" : "abandoned_or_superseded",
                        callId,
                        toolName);
            }
        }
        if (!hadPlaceholder) {
            Loggers.AGENT.info(
                    "[BARGE-ATTR] afterTool hadPlaceholder=false callId={} toolName={} "
                            + "sessionId={} delegation={}",
                    callId,
                    toolName,
                    session.getSessionId(),
                    delegation == null ? "null" : "present");
        }

        Object result = inputs.getToolResult();
        if (!(result instanceof Map<?, ?> resultMap)) {
            Loggers.AGENT.info(
                    "[BARGE-ATTR] afterTool miss reason=no_map_result callId={} toolName={} "
                            + "resultClass={}",
                    callId,
                    toolName,
                    result == null ? "null" : result.getClass().getName());
            completeInFlightDelegation(session, callId);
            return;
        }
        Map<String, Object> normalized = stringifyKeys(resultMap);
        String resultType = stringOrNull(normalized.get("result_type"));

        if (hadPlaceholder) {
            InFlightDelegation effectiveDelegation = resolveEffectiveDelegation(
                    ctx, session, delegation, callId, toolName, inputs);
            String a2aTaskId = stringOrNull(normalized.get("task_id"));
            if (a2aTaskId == null) {
                a2aTaskId = stringOrNull(normalized.get("a2a_task_id"));
            }
            // Incomplete keep-alive handoff is not a real DA result — do not open SA U*.
            if ("background_delegation_handoff".equalsIgnoreCase(resultType)) {
                handoffWithoutBackgroundEvent(ctx, session, effectiveDelegation);
                Loggers.AGENT.info(
                        "[BARGE-ATTR] afterTool decision=handoffWithoutU* callId={} toolName={} "
                                + "hostTaskId={} a2aTaskId={} hadPlaceholder=true",
                        effectiveDelegation.getCallId(),
                        toolName,
                        effectiveDelegation.getHostTaskId(),
                        a2aTaskId);
                return;
            }
            if (BackgroundDelegationEventPublisher.isEnabled(resolveControllerConfig(ctx))) {
                Loggers.AGENT.info(
                        "[BARGE-ATTR] afterTool decision=dispatchBackgroundU* callId={} toolName={} "
                                + "hostTaskId={} resultType={} a2aTaskId={}",
                        effectiveDelegation.getCallId(),
                        toolName,
                        effectiveDelegation.getHostTaskId(),
                        resultType,
                        a2aTaskId);
                dispatchBackgroundCompletion(ctx, session, effectiveDelegation, normalized, resultType);
            } else {
                handoffWithoutBackgroundEvent(ctx, session, effectiveDelegation);
                Loggers.AGENT.info(
                        "[BARGE-ATTR] afterTool decision=handoffWithoutU* reason=publisher_off "
                                + "callId={} toolName={} resultType={}",
                        effectiveDelegation.getCallId(),
                        toolName,
                        resultType);
            }
            return;
        }

        completeInFlightDelegation(session, callId);
        if ("input_required".equalsIgnoreCase(resultType)
                || GatedToolCallKeys.RESULT_TYPE_TOOL_CALL_GATED.equalsIgnoreCase(resultType)) {
            savePending(session, toolName, normalized);
            return;
        }
        if (isTerminalAnswer(resultType)) {
            PendingRemoteDelegation pending = PendingRemoteDelegationStore.get(session);
            if (pending != null && toolName.equalsIgnoreCase(pending.getRemoteAgentId())) {
                if (resumeCall) {
                    String output = stringOrNull(normalized.get("output"));
                    PendingRemoteDelegationStore.clear(session);
                    Map<String, Object> finish = new LinkedHashMap<>();
                    finish.put("output", output != null ? output : "");
                    finish.put("result_type", "answer");
                    finish.put("_force_finish", true);
                    ctx.requestForceFinish(finish);
                    Loggers.AGENT.info(
                            "Cleared pending remote delegation after resume agentId={}",
                            toolName);
                    return;
                }
                PendingRemoteDelegationStore.clear(session);
            }
        }
    }

    private static void cancelRemoteTaskQuietly(PendingRemoteDelegation pending) {
        if (pending == null || pending.getA2aTaskId() == null || pending.getA2aTaskId().isBlank()) {
            return;
        }
        try {
            Object agentInstance = Runner.resourceMgr().getAgent(pending.getRemoteAgentId());
            if (agentInstance instanceof A2aCapableRemoteAgent remoteAgent) {
                remoteAgent.cancelRemoteTask(pending.getA2aTaskId());
            }
        } catch (RuntimeException e) {
            Loggers.AGENT.warning(
                    "Failed to cancel remote task agentId={}, taskId={}: {}",
                    pending.getRemoteAgentId(),
                    pending.getA2aTaskId(),
                    e.getMessage());
        }
    }

    private static InFlightDelegation resolveEffectiveDelegation(
            AgentCallbackContext ctx,
            AgentSessionApi session,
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
        String userQuery = extractQueryFromInputs(inputs);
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

    private static String extractQueryFromInputs(ToolCallInputs inputs) {
        if (inputs == null) {
            return null;
        }
        return InFlightDelegationToolCallFilter.extractQueryFromToolArgs(inputs.getToolArgs());
    }

    private static boolean hasCommittedSyntheticPlaceholder(AgentCallbackContext ctx, String callId) {
        if (callId == null || ctx == null) {
            return false;
        }
        ModelContext modelContext = ctx.getContext();
        if (modelContext == null) {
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

    private static void handoffWithoutBackgroundEvent(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            InFlightDelegation delegation) {
        InFlightDelegationRegistry.complete(session, delegation.getCallId());
        suppressToolResultAndForceFinish(ctx);
        Loggers.AGENT.info(
                "Background delegation handoff without completion event callId={}, toolName={}",
                delegation.getCallId(),
                delegation.getToolName());
    }

    private static void dispatchBackgroundCompletion(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            InFlightDelegation delegation,
            Map<String, Object> toolResult,
            String resultType) {
        // Abandoned / superseded remote results still open U* so the demo UI shows
        // "后台委派·汇总" for the interrupted task (B1 same-DA switch). Matches
        // openjiuwen_extension RemoteAgentDelegationRail#dispatchBackgroundCompletion
        // (no shouldSkipBackgroundSpeakForSuperseded / skipU*).
        if (BackgroundDelegationResultPublisher.isMcpCancelledToolResult(toolResult)) {
            RemoteA2aProgressSpeakBridge.handleTerminalMcpCancelledFromToolResult(
                    ctx,
                    session,
                    toolResult,
                    delegation.getToolName(),
                    delegation.getCallId());
            InFlightDelegationRegistry.complete(session, delegation.getCallId());
            suppressToolResultAndForceFinish(ctx);
            Loggers.AGENT.info(
                    "[BARGE-ATTR] afterTool decision=mcpCancelled callId={} toolName={}",
                    delegation.getCallId(),
                    delegation.getToolName());
            return;
        }
        BackgroundDelegationCompletionPayload payload = BackgroundDelegationCompletionPayload.builder()
                .callId(delegation.getCallId())
                .toolName(delegation.getToolName())
                .userQuery(delegation.getUserQuery())
                .hostTaskId(delegation.getHostTaskId())
                .toolResult(toolResult)
                .resultType(resultType)
                .hadPlaceholder(true)
                .build();
        BackgroundDelegationEventPublisher.publish(ctx.getAgent(), session, payload);
        InFlightDelegationRegistry.complete(session, delegation.getCallId());
        suppressToolResultAndForceFinish(ctx);
        Loggers.AGENT.info(
                "[BARGE-ATTR] afterTool decision=publishedU* callId={} toolName={} hostTaskId={}",
                delegation.getCallId(),
                delegation.getToolName(),
                delegation.getHostTaskId());
    }

    private static void suppressToolResultAndForceFinish(AgentCallbackContext ctx) {
        if (ctx.getInputs() instanceof ToolCallInputs inputs) {
            inputs.setToolMsg(null);
            inputs.setToolResult(null);
        }
        ctx.getExtra().put(InFlightDelegationKeys.SUPPRESS_TOOL_RESULT, true);
        ctx.requestForceFinish(BackgroundDelegationHandoff.forceFinishResult());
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

    private static void savePending(AgentSessionApi session, String toolName, Map<String, Object> result) {
        String taskId = stringOrNull(result.get("task_id"));
        String mcpTaskId = extractMcpTaskId(result);
        String prompt = stringOrNull(result.get("output"));
        if (prompt == null) {
            prompt = stringOrNull(result.get("response"));
        }
        String childConversationId = stringOrNull(result.get("sessionId"));
        if (childConversationId == null) {
            childConversationId = stringOrNull(result.get("conversation_id"));
        }
        if (childConversationId == null) {
            Object active = session.getState(PendingRemoteDelegationKeys.ACTIVE_CHILD_CONVERSATION_KEY);
            childConversationId = stringOrNull(active);
        }
        if (childConversationId == null) {
            childConversationId = PendingRemoteDelegation.buildChildConversationId(
                    session.getSessionId(), toolName);
        }
        PendingRemoteDelegation delegation = PendingRemoteDelegation.builder()
                .remoteAgentId(toolName)
                .a2aTaskId(taskId)
                .childConversationId(childConversationId)
                .pendingPrompt(prompt)
                .remoteBaseUrl(stringOrNull(result.get(PendingRemoteDelegationKeys.REMOTE_BASE_URL)))
                .mcpTaskId(mcpTaskId)
                .build();
        PendingRemoteDelegationStore.save(session, delegation);
        Loggers.AGENT.info(
                "Saved pending remote delegation agentId={}, taskId={}, mcpTaskId={}, childConversationId={}, remoteBaseUrl={}",
                toolName,
                taskId,
                mcpTaskId,
                childConversationId,
                delegation.getRemoteBaseUrl());
    }

    private static String extractMcpTaskId(Map<String, Object> result) {
        Object meta = result.get("_meta");
        if (meta instanceof Map<?, ?> metaMap) {
            String fromMeta = stringOrNull(metaMap.get("mcp_task_id"));
            if (fromMeta != null) {
                return fromMeta;
            }
            return stringOrNull(metaMap.get("async_task_id"));
        }
        return null;
    }

    private static void rememberActiveChildConversation(AgentSessionApi session, Object conversationId) {
        if (conversationId == null || String.valueOf(conversationId).isBlank()) {
            return;
        }
        session.updateState(Map.of(
                PendingRemoteDelegationKeys.ACTIVE_CHILD_CONVERSATION_KEY,
                String.valueOf(conversationId)));
    }

    private static void registerInFlightDelegation(
            AgentSessionApi session,
            String toolName,
            Map<String, Object> args,
            ToolCall toolCall,
            boolean keepPlaceholderCommitted) {
        String callId = resolveCallId(toolCall);
        if (callId == null) {
            return;
        }
        InFlightDelegationRegistry.register(session, InFlightDelegation.builder()
                .callId(callId)
                .toolName(toolName)
                .userQuery(stringOrNull(args.get("query")))
                .hostTaskId(ReactRoundContext.currentHostTaskId())
                .uaTurnSeq(ReactRoundContext.currentHostUaTurnSeq())
                .placeholderCommitted(keepPlaceholderCommitted)
                .build());
    }

    private static void completeInFlightDelegation(AgentSessionApi session, String callId) {
        if (callId != null) {
            InFlightDelegationRegistry.complete(session, callId);
        }
    }

    private static String resolveCallId(ToolCall toolCall) {
        if (toolCall == null || toolCall.getId() == null || toolCall.getId().isBlank()) {
            return null;
        }
        return toolCall.getId();
    }

    private static boolean isRemoteAgentTool(String toolName) {
        return toolName != null && toolName.endsWith("-agent");
    }

    private static boolean isTerminalAnswer(String resultType) {
        if (resultType == null) {
            return true;
        }
        return "answer".equalsIgnoreCase(resultType)
                || "completed".equalsIgnoreCase(resultType)
                || "error".equalsIgnoreCase(resultType);
    }

    private static AgentSessionApi asAgentSession(AgentCallbackContext ctx) {
        if (ctx.getSession() instanceof AgentSessionApi agentSession) {
            return agentSession;
        }
        return null;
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
        String text = String.valueOf(value);
        return text.isBlank() ? null : text;
    }
}
