/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.duplexagent.ua.UaCommitHelper;
import com.openjiuwen.core.duplexagent.schema.ReactRoundContext;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSinkSource;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventEmitter;

import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

/**
 * In-flight A2A {@code delegation_progress} handler on SA while a remote tool call is blocked.
 * <p>
 * Routing is by event shape, not remote agent id:
 * <ul>
 *   <li>MCP Tasks ({@code mcp_task_id} present) + {@code working}/{@code cancelled}: lightweight
 *       commit (U+A buffer, async-events, optional SA text delta) — no synthetic ReAct / LLM.</li>
 *   <li>Other long-hang delegation progress: synthetic {@code remote_delegation_progress} speak
 *       round (legacy navi-style path).</li>
 * </ul>
 */
public final class RemoteA2aProgressSpeakBridge {

    private RemoteA2aProgressSpeakBridge() {
    }

    /**
     * Superseded MCP task closes its original deferred A2A with {@code result_type=answer}. Mirror
     * in-flight {@code delegation_progress} handling: async UI + shared U/A commit + pending cleanup.
     */
    public static void handleTerminalMcpCancelledFromToolResult(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            Map<String, Object> toolResult,
            String toolName,
            String callId) {
        if (!BackgroundDelegationResultPublisher.isMcpCancelledToolResult(toolResult)) {
            return;
        }
        RemoteDelegationProgressPayload payload =
                buildCancelledPayloadFromToolResult(session, toolResult, toolName, callId);
        if (payload == null) {
            return;
        }
        RemoteDelegationMcpTaskLifecycleRegistry.markTerminal(payload.getMcpTaskId(), payload.getStage());
        handleMcpTaskCommit(ctx, session, payload, null);
    }

    public static void forward(
            Map<String, Object> event,
            AgentCallbackContext ctx,
            AgentStreamEventEmitter emitter,
            String toolName) {
        if (event == null || ctx == null || toolName == null || !toolName.endsWith("-agent")) {
            return;
        }
        RemoteDelegationProgressPayload payload =
                RemoteA2aProgressEventParser.parseProgressPayload(event, ctx, toolName);
        if (payload == null) {
            return;
        }
        if (RemoteDelegationProgressPayload.STAGE_WORKING.equalsIgnoreCase(payload.getStage())
                && RemoteDelegationMcpTaskLifecycleRegistry.shouldSuppressWorking(payload.getMcpTaskId())) {
            Loggers.AGENT.info(
                    "[REMOTE-A2A-PROGRESS] skip stale working sessionId={}, mcpTaskId={}",
                    payload.getSaSessionId(),
                    payload.getMcpTaskId());
            return;
        }
        if (payload.isTerminal()) {
            RemoteDelegationMcpTaskLifecycleRegistry.markTerminal(payload.getMcpTaskId(), payload.getStage());
        }
        if (!RemoteA2aProgressEventParser.shouldHandleInFlightProgress(payload.getStage())) {
            if (RemoteDelegationProgressPayload.STAGE_COMPLETED.equalsIgnoreCase(payload.getStage())
                    || RemoteDelegationProgressPayload.STAGE_FAILED.equalsIgnoreCase(payload.getStage())) {
                Loggers.AGENT.info(
                        "[REMOTE-A2A-PROGRESS] skip terminal in-flight; answer via tool return, stage={}, mcpTaskId={}",
                        payload.getStage(),
                        payload.getMcpTaskId());
            }
            return;
        }
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        if (session == null) {
            return;
        }
        if (payload.isMcpTaskProgress()) {
            handleMcpTaskCommit(ctx, session, payload, emitter);
        } else {
            handleSyntheticSpeak(ctx, session, payload);
        }
    }

    private static void handleMcpTaskCommit(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload,
            AgentStreamEventEmitter emitter) {
        String answerText = payload.getMessage();
        if (emitter != null && answerText != null && !answerText.isBlank()) {
            emitter.textDelta(answerText);
        }
        publishAsyncProgress(ctx, payload);
        commitProgressContext(ctx, session, payload, answerText);
        updatePendingDelegation(session, payload);
        Loggers.AGENT.info(
                "[REMOTE-A2A-PROGRESS] committed mcp stage={}, mcpTaskId={}, a2aTaskId={}, toolName={}",
                payload.getStage(),
                payload.getMcpTaskId(),
                payload.getA2aTaskId(),
                payload.getToolName());
    }

    private static void handleSyntheticSpeak(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        RemoteDelegationProgressEventPublisher.publish(ctx.getAgent(), session, payload);
        Loggers.AGENT.info(
                "[REMOTE-A2A-PROGRESS] published speak stage={}, mcpTaskId={}, toolName={}",
                payload.getStage(),
                payload.getMcpTaskId(),
                payload.getToolName());
    }

    private static void commitProgressContext(
            AgentCallbackContext ctx,
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload,
            String answerText) {
        ContextEngine contextEngine = ReactRoundContext.resolveContextEngine(ctx);
        if (contextEngine == null) {
            Loggers.AGENT.warning(
                    "[REMOTE-A2A-PROGRESS] skip commit: missing ContextEngine sessionId={}",
                    session.getSessionId());
            return;
        }
        ModelContext shared = contextEngine.getContext(null, session.getSessionId());
        if (shared == null) {
            Loggers.AGENT.warning(
                    "[REMOTE-A2A-PROGRESS] skip commit: missing shared ModelContext sessionId={}",
                    session.getSessionId());
            return;
        }
        String syntheticUser = RemoteDelegationProgressPayload.buildSyntheticUserQuery(payload);
        String taskRef = payload.getA2aTaskId() != null && !payload.getA2aTaskId().isBlank()
                ? payload.getA2aTaskId()
                : progressTaskRef(payload);
        AssistantMessage assistant = AssistantMessage.builder()
                .content(answerText != null ? answerText : "")
                .build();
        UaCommitHelper.commitBackgroundCompletionUaPair(
                shared,
                syntheticUser,
                assistant,
                taskRef,
                session.getSessionId());
    }

    private static void updatePendingDelegation(
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        if (RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(payload.getStage())) {
            PendingRemoteDelegation pending = PendingRemoteDelegationStore.get(session);
            if (pending != null
                    && payload.getMcpTaskId() != null
                    && payload.getMcpTaskId().equals(pending.getMcpTaskId())) {
                PendingRemoteDelegationStore.clear(session);
            }
            return;
        }
        if (!RemoteDelegationProgressPayload.STAGE_WORKING.equalsIgnoreCase(payload.getStage())) {
            return;
        }
        String remoteAgentId = payload.getToolName();
        if (remoteAgentId == null || remoteAgentId.isBlank()) {
            return;
        }
        PendingRemoteDelegation existing = PendingRemoteDelegationStore.get(session);
        PendingRemoteDelegation.Builder builder = PendingRemoteDelegation.builder()
                .remoteAgentId(remoteAgentId)
                .a2aTaskId(payload.getA2aTaskId() != null
                        ? payload.getA2aTaskId()
                        : existing != null ? existing.getA2aTaskId() : null)
                .mcpTaskId(payload.getMcpTaskId() != null
                        ? payload.getMcpTaskId()
                        : existing != null ? existing.getMcpTaskId() : null)
                .childConversationId(existing != null && existing.getChildConversationId() != null
                        ? existing.getChildConversationId()
                        : PendingRemoteDelegation.buildChildConversationId(session.getSessionId(), remoteAgentId))
                .pendingPrompt(payload.getMessage())
                .remoteBaseUrl(existing != null ? existing.getRemoteBaseUrl() : null)
                .asyncMcpInFlight(true);
        PendingRemoteDelegationStore.save(session, builder.build());
    }

    private static String progressTaskRef(RemoteDelegationProgressPayload payload) {
        String mcpTaskId = payload.getMcpTaskId();
        if (mcpTaskId != null && !mcpTaskId.isBlank()) {
            return "progress-" + mcpTaskId;
        }
        return "progress-" + payload.getStage();
    }

    private static void publishAsyncProgress(AgentCallbackContext ctx, RemoteDelegationProgressPayload payload) {
        McpAsyncTaskResultSink sink = resolveAsyncTaskSink(ctx);
        if (sink == null || payload.getSaSessionId() == null || payload.getSaSessionId().isBlank()) {
            return;
        }
        try {
            sink.publish(payload.getSaSessionId(), payload.toProgressMap());
            Loggers.AGENT.info(
                    "[REMOTE-A2A-PROGRESS] published async stage={}, mcpTaskId={}, sessionId={}",
                    payload.getStage(),
                    payload.getMcpTaskId(),
                    payload.getSaSessionId());
        } catch (RuntimeException e) {
            Loggers.AGENT.warning(
                    "[REMOTE-A2A-PROGRESS] async publish failed stage={}, sessionId={}: {}",
                    payload.getStage(),
                    payload.getSaSessionId(),
                    e.getMessage());
        }
    }

    private static McpAsyncTaskResultSink resolveAsyncTaskSink(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getAgent() == null) {
            return null;
        }
        AbilityManager abilityManager = null;
        if (ctx.getAgent() instanceof DuplexHostAgent host) {
            abilityManager = host.getAbilityManager();
        }
        return abilityManager instanceof McpAsyncTaskResultSinkSource source
                ? source.getMcpAsyncTaskResultSink()
                : null;
    }

    /** @deprecated use {@link RemoteA2aProgressEventParser#shouldHandleInFlightProgress} */
    static boolean shouldPublishInFlightProgress(String stage) {
        return RemoteA2aProgressEventParser.shouldHandleInFlightProgress(stage);
    }

    private static RemoteDelegationProgressPayload buildCancelledPayloadFromToolResult(
            AgentSessionApi session,
            Map<String, Object> toolResult,
            String toolName,
            String callId) {
        if (session == null || toolResult == null) {
            return null;
        }
        String message = BackgroundDelegationResultPublisher.extractToolResultMessage(toolResult);
        if (message.isBlank()) {
            return null;
        }
        String mcpTaskId = BackgroundDelegationResultPublisher.readMetaString(toolResult, "mcp_task_id");
        if (mcpTaskId == null) {
            return null;
        }
        String a2aTaskId = firstNonBlank(
                BackgroundDelegationResultPublisher.readMetaString(toolResult, "a2a_task_id"),
                stringOrNull(toolResult.get("task_id")));
        return RemoteDelegationProgressPayload.builder()
                .saSessionId(session.getSessionId())
                .stage(RemoteDelegationProgressPayload.STAGE_CANCELLED)
                .message(message)
                .toolName(toolName)
                .mcpTaskId(mcpTaskId)
                .a2aTaskId(a2aTaskId)
                .callId(callId)
                .build();
    }

    private static String firstNonBlank(String... values) {
        if (values == null) {
            return null;
        }
        for (String value : values) {
            if (value != null && !value.isBlank()) {
                return value.trim();
            }
        }
        return null;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
    }
}
