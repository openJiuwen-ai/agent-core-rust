/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.duplexagent.ua.UaCommitHelper;
import com.openjiuwen.core.duplexagent.schema.MessageMetadataKeys;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;
import com.openjiuwen.core.duplexagent.schema.InFlightPlaceholderFormatter;
import com.openjiuwen.core.duplexagent.schema.InFlightPlaceholderContent;
import com.openjiuwen.core.duplexagent.schema.GatedToolCallRegistry;

/**
 * Commits synthetic TA pairs for tool calls still in-flight when a new user turn arrives.
 * Covers registered remote delegations plus any dangling assistant tool_call row (including local
 * MCP tools such as {@code search_poi}) so parallel session queries can mockT/mockA and continue.
 * <p>
 * When the tool has already finished but UA-atomic staging has not yet flushed T into the shared
 * buffer (T ready / A still streaming), closes history with the <em>real</em> T and any partial
 * assistant text instead of a fake "still executing" placeholder.
 * <p>
 * ToolCalls registered in {@link GatedToolCallRegistry} are excluded: they are parked for SA
 * cross-DA approval and must keep the same callId until real MCP runs (no synthetic T, no
 * barge-in supersede/abandon for that call / its waiting host).
 * <p>
 * Also marks the interrupted host React task(s) as superseded so they stop writing into the
 * shared session buffer ({@link SupersededHostTaskStore}).
 */
public final class InFlightPlaceholderService {

    private InFlightPlaceholderService() {
    }

    /**
     * Host React task ids that should cooperatively hand off planned toolCalls then force-finish
     * after placeholders were committed for this user turn (no hard interrupt cancel).
     */
    public record CommitResult(Set<String> supersededHostTaskIds, Set<String> abandonedCallIds) {
        public static CommitResult empty() {
            return new CommitResult(Set.of(), Set.of());
        }
    }

    public static CommitResult commitPlaceholdersForNewUserTurn(
            ContextEngine contextEngine,
            AgentSessionApi session,
            int newUaTurnSeq) {
        return commitPlaceholdersForNewUserTurn(
                contextEngine, session, newUaTurnSeq, InFlightPlaceholderFormatter.DEFAULT);
    }

    public static CommitResult commitPlaceholdersForNewUserTurn(
            ContextEngine contextEngine,
            AgentSessionApi session,
            int newUaTurnSeq,
            InFlightPlaceholderFormatter formatter) {
        InFlightPlaceholderFormatter resolvedFormatter = formatter != null
                ? formatter
                : InFlightPlaceholderFormatter.DEFAULT;
        if (contextEngine == null || session == null) {
            return CommitResult.empty();
        }
        ModelContext modelContext = contextEngine.getContext(null, session.getSessionId());
        if (modelContext == null) {
            return CommitResult.empty();
        }
        List<BaseMessage> messages = modelContext.getMessages();
        Map<String, DanglingCall> danglingByCallId = findDanglingToolCalls(messages);
        Set<String> supersededHosts = new LinkedHashSet<>();
        Set<String> abandonedCalls = new LinkedHashSet<>();

        String sessionId = session.getSessionId();
        for (InFlightDelegation delegation : InFlightDelegationRegistry.listNeedingPlaceholder(session)) {
            if (GatedToolCallRegistry.isGated(session, delegation.getCallId())) {
                continue;
            }
            if (hasToolResponseForCallId(messages, delegation.getCallId())) {
                InFlightDelegationRegistry.markPlaceholderCommitted(session, delegation.getCallId());
                continue;
            }
            if (!danglingByCallId.containsKey(delegation.getCallId())) {
                continue;
            }
            DanglingCall dangling = danglingByCallId.get(delegation.getCallId());
            InFlightDelegation withHost = ensureHostTaskId(delegation, dangling);
            if (tryCommitRealToolResultClosing(modelContext, session, sessionId, withHost, dangling)) {
                rememberSupersede(session, supersededHosts, abandonedCalls, withHost, false);
                continue;
            }
            commitPlaceholder(modelContext, session, withHost, resolvedFormatter);
            rememberSupersede(session, supersededHosts, abandonedCalls, withHost, true);
        }
        for (DanglingCall dangling : danglingByCallId.values()) {
            if (GatedToolCallRegistry.isGated(session, dangling.callId())) {
                continue;
            }
            InFlightDelegation existing = InFlightDelegationRegistry.get(session, dangling.callId());
            if (existing != null && existing.isPlaceholderCommitted()) {
                continue;
            }
            if (hasToolResponseForCallId(messages, dangling.callId())) {
                continue;
            }
            InFlightDelegation delegation = existing != null
                    ? ensureHostTaskId(existing, dangling)
                    : InFlightDelegation.builder()
                            .callId(dangling.callId())
                            .toolName(dangling.toolName())
                            .userQuery(dangling.userQuery())
                            .hostTaskId(dangling.hostTaskId())
                            .uaTurnSeq(newUaTurnSeq)
                            .placeholderCommitted(false)
                            .build();
            if (tryCommitRealToolResultClosing(modelContext, session, sessionId, delegation, dangling)) {
                rememberSupersede(session, supersededHosts, abandonedCalls, delegation, false);
                continue;
            }
            if (existing == null) {
                InFlightDelegationRegistry.register(session, delegation);
            } else if (existing.getHostTaskId() == null || existing.getHostTaskId().isBlank()) {
                InFlightDelegationRegistry.register(session, delegation);
            }
            commitPlaceholder(modelContext, session, delegation, resolvedFormatter);
            rememberSupersede(session, supersededHosts, abandonedCalls, delegation, true);
        }

        // Do not supersede a host that still has WAITING gated toolCalls (same-callId park).
        supersededHosts.removeIf(hostTaskId -> GatedToolCallRegistry.hasWaitingForHost(session, hostTaskId));

        for (String hostTaskId : supersededHosts) {
            SupersededHostTaskStore.mark(session, hostTaskId, abandonedCalls);
        }
        if (supersededHosts.isEmpty() && !abandonedCalls.isEmpty()) {
            SupersededHostTaskStore.mark(session, null, abandonedCalls);
        }
        return new CommitResult(Set.copyOf(supersededHosts), Set.copyOf(abandonedCalls));
    }

    private static void rememberSupersede(
            AgentSessionApi session,
            Set<String> supersededHosts,
            Set<String> abandonedCalls,
            InFlightDelegation delegation,
            boolean abandonCall) {
        if (delegation == null) {
            return;
        }
        if (delegation.getCallId() != null
                && !delegation.getCallId().isBlank()
                && GatedToolCallRegistry.isGated(session, delegation.getCallId())) {
            return;
        }
        // Real-T close must not mark abandoned: otherwise ReactLoop republishes staging as U*.
        if (abandonCall && delegation.getCallId() != null && !delegation.getCallId().isBlank()) {
            abandonedCalls.add(delegation.getCallId());
        }
        String hostTaskId = delegation.getHostTaskId();
        if (hostTaskId != null && !hostTaskId.isBlank()
                && !"in-flight-placeholder".equals(hostTaskId)
                && !GatedToolCallRegistry.hasWaitingForHost(session, hostTaskId)) {
            supersededHosts.add(hostTaskId);
        }
    }

    /**
     * T already finished (UA-staged) but not yet in the shared buffer: commit real T + partial A.
     *
     * @return true when a real closing was written (caller must not synthesize in-flight T*A*)
     */
    private static boolean tryCommitRealToolResultClosing(
            ModelContext modelContext,
            AgentSessionApi session,
            String sessionId,
            InFlightDelegation delegation,
            DanglingCall dangling) {
        if (delegation == null || delegation.getCallId() == null) {
            return false;
        }
        String callId = delegation.getCallId();
        ToolMessage realT = InFlightCompletedToolStore.getTool(sessionId, callId);
        if (realT == null) {
            return false;
        }
        String hostTaskId = delegation.getHostTaskId();
        if ((hostTaskId == null || hostTaskId.isBlank()) && dangling != null) {
            hostTaskId = dangling.hostTaskId();
        }
        if (hostTaskId == null || hostTaskId.isBlank()) {
            hostTaskId = "in-flight-placeholder";
        }
        String partialA = InFlightCompletedToolStore.getPartialAssistant(sessionId, hostTaskId);
        String closedPartialA = InterruptedAssistantXmlCloser.closeOpenTags(
                partialA != null ? partialA : "");
        AssistantMessage closingA = AssistantMessage.builder()
                .content(closedPartialA)
                .build();
        UaCommitHelper.commitTaPair(modelContext, List.of(realT), closingA, hostTaskId, 0);
        InFlightCompletedToolStore.removeTool(sessionId, callId);
        InFlightDelegationRegistry.complete(session, callId);
        Loggers.AGENT.info(
                "[BARGE-REAL-T] callId={}, toolName={}, hostTaskId={}, "
                        + "T:toolCallId={},content={}, partialALen={}, closedPartialALen={}, "
                        + "rail=real_t_ready",
                callId,
                delegation.getToolName(),
                hostTaskId,
                callId,
                oneLine(realT.getContentAsString()),
                partialA != null ? partialA.length() : 0,
                closedPartialA.length());
        return true;
    }

    private static InFlightDelegation ensureHostTaskId(InFlightDelegation delegation, DanglingCall dangling) {
        if (delegation == null) {
            return null;
        }
        if (delegation.getHostTaskId() != null && !delegation.getHostTaskId().isBlank()) {
            return delegation;
        }
        if (dangling == null || dangling.hostTaskId() == null || dangling.hostTaskId().isBlank()) {
            return delegation;
        }
        return InFlightDelegation.builder()
                .callId(delegation.getCallId())
                .toolName(delegation.getToolName())
                .userQuery(delegation.getUserQuery())
                .hostTaskId(dangling.hostTaskId())
                .uaTurnSeq(delegation.getUaTurnSeq())
                .placeholderCommitted(delegation.isPlaceholderCommitted())
                .build();
    }

    private static void commitPlaceholder(
            ModelContext modelContext,
            AgentSessionApi session,
            InFlightDelegation delegation,
            InFlightPlaceholderFormatter formatter) {
        String callId = delegation.getCallId();
        String toolName = delegation.getToolName();
        String hostTaskId = delegation.getHostTaskId();
        if (hostTaskId == null || hostTaskId.isBlank()) {
            hostTaskId = "in-flight-placeholder";
        }

        Map<String, Object> metadata = new HashMap<>();
        metadata.put(InFlightDelegationKeys.METADATA_SYNTHETIC, true);
        metadata.put(InFlightDelegationKeys.METADATA_IN_FLIGHT, true);
        metadata.put(InFlightDelegationKeys.METADATA_DELEGATION_STATUS,
                InFlightDelegationKeys.METADATA_DELEGATION_STATUS_EXECUTING);
        metadata.put(InFlightDelegationKeys.METADATA_TOOL_NAME, toolName);

        InFlightPlaceholderContent content = formatter.format(
                delegation.getToolName(), delegation.getUserQuery());
        ToolMessage syntheticT = ToolMessage.builder()
                .toolCallId(callId)
                .content(content.toolMessageContent())
                .metadata(metadata)
                .build();
        Map<String, Object> assistantMetadata = new HashMap<>();
        assistantMetadata.put(InFlightDelegationKeys.METADATA_SYNTHETIC, true);
        assistantMetadata.put(InFlightDelegationKeys.METADATA_IN_FLIGHT, true);
        AssistantMessage syntheticA = AssistantMessage.builder()
                .content(content.assistantMessageContent())
                .metadata(assistantMetadata)
                .build();

        UaCommitHelper.commitTaPair(modelContext, List.of(syntheticT), syntheticA, hostTaskId, 0);
        InFlightDelegationRegistry.markPlaceholderCommitted(session, callId);
        String tContent = oneLine(content.toolMessageContent());
        String aContent = oneLine(content.assistantMessageContent());
        Loggers.AGENT.info(
                "[BARGE-PLACEHOLDER] callId={}, toolName={}, hostTaskId={}, "
                        + "T:toolCallId={},content={},rail=in_flight_t, "
                        + "A:{},rail=in_flight_a",
                callId,
                toolName,
                hostTaskId,
                callId,
                tContent,
                aContent);
    }

    private static String oneLine(String text) {
        if (text == null || text.isEmpty()) {
            return "";
        }
        return text.replace('\r', ' ').replace('\n', ' ').trim();
    }

    private static boolean hasToolResponseForCallId(List<BaseMessage> messages, String callId) {
        if (callId == null || messages == null) {
            return false;
        }
        for (BaseMessage message : messages) {
            if (message instanceof ToolMessage toolMessage && callId.equals(toolMessage.getToolCallId())) {
                return true;
            }
        }
        return false;
    }

    static Map<String, DanglingCall> findDanglingToolCalls(List<BaseMessage> messages) {
        Map<String, DanglingCall> pending = new LinkedHashMap<>();
        if (messages == null) {
            return pending;
        }
        for (BaseMessage message : messages) {
            if (message instanceof AssistantMessage assistantMessage
                    && assistantMessage.getToolCalls() != null) {
                String hostTaskId = taskRefOf(assistantMessage);
                for (ToolCall toolCall : assistantMessage.getToolCalls()) {
                    if (toolCall == null || toolCall.getId() == null) {
                        continue;
                    }
                    String query = InFlightDelegationToolCallFilter.extractQueryFromToolArgs(toolCall.getArguments());
                    pending.put(
                            toolCall.getId(),
                            new DanglingCall(toolCall.getId(), toolCall.getName(), query, hostTaskId));
                }
            }
            if (message instanceof ToolMessage toolMessage && toolMessage.getToolCallId() != null) {
                pending.remove(toolMessage.getToolCallId());
            }
        }
        return pending;
    }

    private static String taskRefOf(AssistantMessage assistantMessage) {
        Map<String, Object> metadata = assistantMessage.getMetadata();
        if (metadata == null) {
            return null;
        }
        Object raw = metadata.get(MessageMetadataKeys.TASK_REF_KEY);
        if (raw == null) {
            return null;
        }
        String taskRef = String.valueOf(raw);
        return taskRef.isBlank() ? null : taskRef;
    }

    record DanglingCall(String callId, String toolName, String userQuery, String hostTaskId) {
    }
}
