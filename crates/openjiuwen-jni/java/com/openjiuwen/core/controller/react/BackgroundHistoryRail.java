/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.react;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.delegation.InFlightDelegationKeys;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Optional read-path rail for background completion rounds: merges shared session-buffer
 * history into {@link ModelCallInputs#getMessages()} before the model call.
 * <p>
 * Background rounds write to {@link BackgroundCompletionPolicy#resolveBackgroundContextId(String)}
 * and default to isolated history (system + per-task buffer only). Register this rail when
 * a background round should also see user-round context from the shared buffer.
 */
public final class BackgroundHistoryRail extends AgentRail {

    public enum Mode {
        /** No shared-buffer merge (registering this rail with ISOLATED is a no-op). */
        ISOLATED,
        /** Merge full shared session history after system messages. */
        FULL_SESSION,
        /**
         * Merge shared history but drop in-flight placeholders: synthetic {@code T*} rows and any
         * assistant {@code tool_calls} that were only closed by those placeholders (avoids dangling
         * {@code A₁(tool_calls)} when {@code T*} is omitted). Placeholder closing {@code A*} with
         * empty/short content and no remaining tool_calls is also omitted.
         */
        SINCE_PLACEHOLDER
    }

    private final Mode mode;

    public BackgroundHistoryRail() {
        this(Mode.FULL_SESSION);
    }

    public BackgroundHistoryRail(Mode mode) {
        this.mode = mode != null ? mode : Mode.FULL_SESSION;
        setPriority(12);
    }

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        if (!ReactLoop.isBackgroundCompletionRound() || mode == Mode.ISOLATED) {
            return;
        }
        if (!(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        List<Object> messages = inputs.getMessages();
        if (messages == null || messages.isEmpty()) {
            return;
        }

        ContextEngine contextEngine = ReactLoop.resolveContextEngine(ctx);
        AgentSessionApi session = ctx.getSession() instanceof AgentSessionApi agentSession
                ? agentSession
                : null;
        List<BaseMessage> sharedHistory = loadSharedHistory(contextEngine, session);
        if (sharedHistory.isEmpty()) {
            return;
        }

        List<Object> merged = new ArrayList<>(messages.size() + sharedHistory.size());
        int insertIndex = 0;
        for (Object message : messages) {
            merged.add(message);
            if (message instanceof SystemMessage || isSystemRole(message)) {
                insertIndex = merged.size();
            }
        }
        merged.addAll(insertIndex, sharedHistory);
        inputs.setMessages(merged);
    }

    private List<BaseMessage> loadSharedHistory(ContextEngine contextEngine, AgentSessionApi session) {
        if (contextEngine == null || session == null) {
            return List.of();
        }
        ModelContext shared = contextEngine.getContext(null, session.getSessionId());
        if (shared == null) {
            return List.of();
        }
        List<BaseMessage> messages = shared.getMessages();
        if (messages == null || messages.isEmpty()) {
            return List.of();
        }
        if (mode == Mode.FULL_SESSION) {
            return messages;
        }
        return filterSincePlaceholder(messages);
    }

    /**
     * Drop synthetic in-flight {@code T*} and the tool_calls they closed, so U* does not see
     * unpaired {@code A(tool_calls)} or placeholder-only {@code A*}.
     */
    static List<BaseMessage> filterSincePlaceholder(List<BaseMessage> messages) {
        Set<String> syntheticCallIds = new HashSet<>();
        for (BaseMessage message : messages) {
            if (isSyntheticInFlightPlaceholder(message) && message instanceof ToolMessage toolMessage) {
                if (toolMessage.getToolCallId() != null && !toolMessage.getToolCallId().isBlank()) {
                    syntheticCallIds.add(toolMessage.getToolCallId());
                }
            }
        }
        List<BaseMessage> filtered = new ArrayList<>(messages.size());
        for (BaseMessage message : messages) {
            if (isSyntheticInFlightPlaceholder(message)) {
                continue;
            }
            if (message instanceof AssistantMessage assistantMessage
                    && assistantMessage.getToolCalls() != null
                    && !assistantMessage.getToolCalls().isEmpty()) {
                List<ToolCall> kept = new ArrayList<>();
                for (ToolCall toolCall : assistantMessage.getToolCalls()) {
                    if (toolCall == null || toolCall.getId() == null) {
                        continue;
                    }
                    if (!syntheticCallIds.contains(toolCall.getId())) {
                        kept.add(toolCall);
                    }
                }
                if (kept.isEmpty()) {
                    // Tool-call-only assistant that was solely closed by synthetic T* — drop it.
                    continue;
                }
                if (kept.size() != assistantMessage.getToolCalls().size()) {
                    filtered.add(AssistantMessage.builder()
                            .content(assistantMessage.getContentAsString())
                            .toolCalls(kept)
                            .metadata(assistantMessage.getMetadata())
                            .build());
                } else {
                    filtered.add(message);
                }
                continue;
            }
            filtered.add(message);
        }
        return filtered;
    }

    private static boolean isSystemRole(Object message) {
        return message instanceof BaseMessage baseMessage && "system".equals(baseMessage.getRole());
    }

    private static boolean isSyntheticInFlightPlaceholder(BaseMessage message) {
        Map<String, Object> metadata = null;
        if (message instanceof ToolMessage toolMessage) {
            metadata = toolMessage.getMetadata();
        } else if (message instanceof AssistantMessage assistantMessage) {
            metadata = assistantMessage.getMetadata();
        }
        return metadata != null
                && Boolean.TRUE.equals(metadata.get(InFlightDelegationKeys.METADATA_SYNTHETIC))
                && Boolean.TRUE.equals(metadata.get(InFlightDelegationKeys.METADATA_IN_FLIGHT));
    }
}
