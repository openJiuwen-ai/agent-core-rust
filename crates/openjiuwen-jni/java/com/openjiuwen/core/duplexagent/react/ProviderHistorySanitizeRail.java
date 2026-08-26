/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.duplexagent.DuplexAbilityManager;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;

import java.util.ArrayList;
import java.util.List;

/**
 * Before-provider history repair for OpenAI-compatible chat APIs (e.g. DashScope).
 *
 * <ul>
 *   <li>Unwrap double-encoded {@code tool_calls[].arguments} JSON strings</li>
 *   <li>Insert a closing assistant between {@code tool} and a following {@code user}
 *       so the request is not {@code … → tool → user} (common HTTP 400)</li>
 * </ul>
 */
public final class ProviderHistorySanitizeRail extends AgentRail {

    public ProviderHistorySanitizeRail() {
        // Before ModelCallLoggingRail(50); same priority as BackgroundHistoryRail.
        setPriority(12);
    }

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        if (!(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        List<Object> messages = inputs.getMessages();
        if (messages == null || messages.isEmpty()) {
            return;
        }
        List<Object> rewritten = rewrite(messages);
        if (rewritten != messages) {
            inputs.setMessages(rewritten);
        }
    }

    static List<Object> rewrite(List<Object> messages) {
        boolean changed = false;
        List<Object> out = new ArrayList<>(messages.size() + 2);
        for (int i = 0; i < messages.size(); i++) {
            Object message = messages.get(i);
            Object normalized = normalizeAssistantToolArgs(message);
            if (normalized != message) {
                changed = true;
            }
            out.add(normalized);
            if (normalized instanceof ToolMessage
                    && i + 1 < messages.size()
                    && messages.get(i + 1) instanceof UserMessage) {
                out.add(AssistantMessage.builder().content("").build());
                changed = true;
            }
        }
        return changed ? out : messages;
    }

    private static Object normalizeAssistantToolArgs(Object message) {
        if (!(message instanceof AssistantMessage assistant)
                || assistant.getToolCalls() == null
                || assistant.getToolCalls().isEmpty()) {
            return message;
        }
        List<ToolCall> normalized =
                DuplexAbilityManager.normalizeToolCallsForHistory(assistant.getToolCalls());
        if (normalized == assistant.getToolCalls() || sameToolCallArgs(assistant.getToolCalls(), normalized)) {
            return message;
        }
        return AssistantMessage.builder()
                .content(assistant.getContentAsString())
                .toolCalls(normalized)
                .metadata(assistant.getMetadata())
                .build();
    }

    private static boolean sameToolCallArgs(List<ToolCall> left, List<ToolCall> right) {
        if (left == null || right == null || left.size() != right.size()) {
            return false;
        }
        for (int i = 0; i < left.size(); i++) {
            ToolCall a = left.get(i);
            ToolCall b = right.get(i);
            if (a == b) {
                continue;
            }
            if (a == null || b == null) {
                return false;
            }
            String aa = a.getArguments() == null ? "" : a.getArguments();
            String bb = b.getArguments() == null ? "" : b.getArguments();
            if (!aa.equals(bb)) {
                return false;
            }
        }
        return true;
    }
}
