/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.duplexagent.delegation.SupersededHostTaskStore;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;

import java.util.ArrayList;
import java.util.List;
import java.util.Set;

/**
 * FG / subsequent React model-call filter: drop ToolMessages (and empty tool_call-only Assistants)
 * whose {@code tool_call_id} was abandoned when a newer user turn committed in-flight placeholders.
 * <p>
 * Call-id based only — no tool-name / domain vocabulary heuristics.
 */
public final class AbandonedCallHistoryFilterRail extends AgentRail {

    public AbandonedCallHistoryFilterRail() {
        setPriority(13);
    }

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        if (ReactLoop.isBackgroundCompletionRound()) {
            return;
        }
        if (!(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        if (session == null) {
            return;
        }
        Set<String> abandoned = SupersededHostTaskStore.abandonedCallIds(session);
        if (abandoned.isEmpty()) {
            return;
        }
        List<Object> messages = inputs.getMessages();
        if (messages == null || messages.isEmpty()) {
            return;
        }
        List<Object> filtered = new ArrayList<>(messages.size());
        for (Object message : messages) {
            if (shouldDrop(message, abandoned)) {
                continue;
            }
            Object rewritten = rewriteAssistantIfNeeded(message, abandoned);
            if (rewritten != null) {
                filtered.add(rewritten);
            }
        }
        inputs.setMessages(filtered);
    }

    private static boolean shouldDrop(Object message, Set<String> abandoned) {
        if (message instanceof ToolMessage toolMessage) {
            String callId = toolMessage.getToolCallId();
            return callId != null && abandoned.contains(callId);
        }
        return false;
    }

    private static Object rewriteAssistantIfNeeded(Object message, Set<String> abandoned) {
        if (!(message instanceof AssistantMessage assistantMessage)
                || assistantMessage.getToolCalls() == null
                || assistantMessage.getToolCalls().isEmpty()) {
            return message;
        }
        List<ToolCall> kept = new ArrayList<>();
        for (ToolCall toolCall : assistantMessage.getToolCalls()) {
            if (toolCall == null || toolCall.getId() == null) {
                continue;
            }
            if (!abandoned.contains(toolCall.getId())) {
                kept.add(toolCall);
            }
        }
        if (kept.size() == assistantMessage.getToolCalls().size()) {
            return message;
        }
        if (kept.isEmpty()) {
            String content = assistantMessage.getContentAsString();
            if (content == null || content.isBlank()) {
                // Tool-call-only assistant closed solely by abandoned calls — drop.
                return null;
            }
            return AssistantMessage.builder()
                    .content(content)
                    .metadata(assistantMessage.getMetadata())
                    .build();
        }
        return AssistantMessage.builder()
                .content(assistantMessage.getContentAsString())
                .toolCalls(kept)
                .metadata(assistantMessage.getMetadata())
                .build();
    }
}
