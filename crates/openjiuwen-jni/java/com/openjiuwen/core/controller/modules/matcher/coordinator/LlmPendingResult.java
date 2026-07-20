/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;

import java.util.List;

/**
 * LLM response waiting to be flushed into context and parsed into intents.
 */
public class LlmPendingResult {

    private final AssistantMessage response;
    private final UserMessage userMessage;
    private final ModelContext context;
    private final Event event;
    private final long completeTimeMs;
    private final List<com.openjiuwen.core.controller.schema.Task> pendingTasks;

    public LlmPendingResult(
            AssistantMessage response,
            UserMessage userMessage,
            ModelContext context,
            Event event
    ) {
        this(response, userMessage, context, event, null);
    }

    public LlmPendingResult(
            AssistantMessage response,
            UserMessage userMessage,
            ModelContext context,
            Event event,
            List<com.openjiuwen.core.controller.schema.Task> pendingTasks
    ) {
        this.response = response;
        this.userMessage = userMessage;
        this.context = context;
        this.event = event;
        this.pendingTasks = pendingTasks != null ? List.copyOf(pendingTasks) : List.of();
        this.completeTimeMs = System.currentTimeMillis();
    }

    public AssistantMessage getResponse() {
        return response;
    }

    public UserMessage getUserMessage() {
        return userMessage;
    }

    public ModelContext getContext() {
        return context;
    }

    public Event getEvent() {
        return event;
    }

    public long getCompleteTimeMs() {
        return completeTimeMs;
    }

    public List<com.openjiuwen.core.controller.schema.Task> getPendingTasks() {
        return pendingTasks;
    }

    public boolean hasPendingTasks() {
        return !pendingTasks.isEmpty();
    }

    public boolean hasToolCalls() {
        return response.getToolCalls() != null && !response.getToolCalls().isEmpty();
    }
}
