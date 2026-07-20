/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.react;

import com.openjiuwen.core.foundation.tool.mcp.tasks.McpAsyncTaskResultSink;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.stream.AgentStreamEvent;
import com.openjiuwen.core.singleagent.stream.AgentStreamEventEmitter;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;

/**
 * {@link AgentStreamEventEmitter} that forwards agent lifecycle events to the async SSE sink
 * for background delegation completion rounds.
 */
public final class BackgroundCompletionAsyncEventEmitter {

    public static final String CONTEXT_KEY = "_background_completion_async_event_emitter";

    private final AgentSessionApi session;
    private final McpAsyncTaskResultSink sink;
    private final String replyId;

    private BackgroundCompletionAsyncEventEmitter(AgentSessionApi session, McpAsyncTaskResultSink sink) {
        this.session = session;
        this.sink = sink;
        this.replyId = UUID.randomUUID().toString().replace("-", "");
    }

    public static BackgroundCompletionAsyncEventEmitter create(
            AgentSessionApi session,
            McpAsyncTaskResultSink sink) {
        if (session == null || sink == null) {
            return null;
        }
        return new BackgroundCompletionAsyncEventEmitter(session, sink);
    }

    public String replyId() {
        return replyId;
    }

    public void agentStart() {
        publish(AgentStreamEvent.agentStart(replyId));
    }

    public void agentResult(Map<String, Object> result) {
        publish(AgentStreamEvent.agentResult(replyId, result));
    }

    public void agentEnd() {
        publish(AgentStreamEvent.agentEnd(replyId));
    }

    public void modelCallStart() {
        publish(AgentStreamEvent.modelCallStart(replyId));
    }

    public void modelCallEnd(Map<String, Object> usage) {
        publish(AgentStreamEvent.modelCallEnd(replyId, usage));
    }

    public void textDelta(String text) {
        if (text == null || text.isBlank()) {
            return;
        }
        modelCallStart();
        publish(AgentStreamEvent.textBlockDelta(replyId, "text", text));
    }

    public void toolCallStart(String toolCallId, String toolName) {
        publish(AgentStreamEvent.toolCallStart(replyId, toolCallId, toolName));
    }

    public void toolCallEnd(String toolCallId, String toolName) {
        publish(AgentStreamEvent.toolCallEnd(replyId, toolCallId, toolName));
    }

    public void toolResultStart(String toolCallId, String toolName) {
        publish(AgentStreamEvent.toolResultStart(replyId, toolCallId, toolName));
    }

    public void toolResultTextDelta(String toolCallId, String toolName, String text) {
        if (text == null || text.isBlank()) {
            return;
        }
        toolResultStart(toolCallId, toolName);
        publish(AgentStreamEvent.toolResultTextDelta(replyId, toolCallId, toolName, text, null));
    }

    public void toolResultEnd(String toolCallId, String toolName, String state) {
        publish(AgentStreamEvent.toolResultEnd(replyId, toolCallId, toolName, state));
    }

    private void publish(AgentStreamEvent event) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("stage", "background_agent_event");
        payload.put("event_type", event.getType().name().toLowerCase());
        payload.put("reply_id", event.getReplyId());
        if (!event.getPayload().isEmpty()) {
            payload.put("event_payload", event.getPayload());
        }
        sink.publish(session.getSessionId(), payload);
    }
}
