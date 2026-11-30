/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;

import java.util.List;

/**
 * Matcher abstraction for routing user input to task types and tool calls.
 */
public interface TaskMatcher {

    /**
     * Priority value; lower numbers run first.
     */
    int getPriority();

    /**
     * Stable matcher identifier for logging and registry lookup.
     */
    String getMatcherId();

    /**
     * Match the user query against this matcher.
     */
    MatchResult match(String query, MatchContext context);

    /**
     * Build tool calls from a successful match result.
     */
    List<ToolCall> buildToolCalls(MatchResult result, MatchContext context, Task task);

    /**
     * Build an assistant message that can be flushed into model context.
     */
    default AssistantMessage buildAssistantMessage(List<ToolCall> toolCalls, MatchResult result) {
        if (toolCalls == null || toolCalls.isEmpty()) {
            String content = result.presetAnswer() != null ? String.valueOf(result.presetAnswer()) : null;
            return new AssistantMessage(content);
        }
        AssistantMessage message = new AssistantMessage(asString(null));
        message.setToolCalls(toolCalls);
        return message;
    }

    private static String asString(Object value) {
        return value instanceof String s ? s : null;
    }
}
