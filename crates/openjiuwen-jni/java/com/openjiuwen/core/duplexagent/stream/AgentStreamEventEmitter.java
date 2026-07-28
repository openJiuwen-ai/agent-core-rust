/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.stream;

import com.openjiuwen.core.session.AgentSessionApi;

import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Emits {@link AgentStreamEvent}s into an {@link AgentSessionApi} when agent-event streaming is enabled.
 */
public final class AgentStreamEventEmitter {

    public static final String CONTEXT_KEY = "_agent_stream_event_emitter";

    private static final String TEXT_BLOCK_ID = "text";

    private final AgentSessionApi session;
    private final String replyId;
    private final AtomicBoolean agentStarted = new AtomicBoolean();
    private final AtomicBoolean modelCallOpen = new AtomicBoolean();
    private final AtomicBoolean textBlockOpen = new AtomicBoolean();
    private final Set<String> openToolCalls = ConcurrentHashMap.newKeySet();
    private final Set<String> openToolResults = ConcurrentHashMap.newKeySet();
    private final Set<String> streamedToolResultIds = ConcurrentHashMap.newKeySet();

    private AgentStreamEventEmitter(AgentSessionApi session, String replyId) {
        this.session = session;
        this.replyId = replyId;
    }

    public static AgentStreamEventEmitter maybeCreate(AgentSessionApi session) {
        if (session == null || !AgentStreamSessionSupport.hasAgentEvents(session)) {
            return null;
        }
        return new AgentStreamEventEmitter(session, UUID.randomUUID().toString().replace("-", ""));
    }

    public String replyId() {
        return replyId;
    }

    public void agentStart() {
        if (agentStarted.compareAndSet(false, true)) {
            write(AgentStreamEvent.agentStart(replyId));
        }
    }

    public void agentResult(Map<String, Object> result) {
        write(AgentStreamEvent.agentResult(replyId, result));
    }

    public void agentEnd() {
        closeOpenBlocks();
        write(AgentStreamEvent.agentEnd(replyId));
    }

    public void modelCallStart() {
        agentStart();
        closeTextBlock();
        if (modelCallOpen.compareAndSet(false, true)) {
            write(AgentStreamEvent.modelCallStart(replyId));
        }
    }

    public void modelCallEnd(Map<String, Object> usage) {
        closeTextBlock();
        if (modelCallOpen.compareAndSet(true, false)) {
            write(AgentStreamEvent.modelCallEnd(replyId, usage));
        }
    }

    public void textDelta(String text) {
        if (text == null || text.isBlank()) {
            return;
        }
        modelCallStart();
        if (textBlockOpen.compareAndSet(false, true)) {
            write(AgentStreamEvent.textBlockStart(replyId, TEXT_BLOCK_ID));
        }
        write(AgentStreamEvent.textBlockDelta(replyId, TEXT_BLOCK_ID, text));
    }

    public void toolCallStart(String toolCallId, String toolName) {
        agentStart();
        if (toolCallId != null && openToolCalls.add(toolCallId)) {
            write(AgentStreamEvent.toolCallStart(replyId, toolCallId, toolName));
        }
    }

    public void toolCallEnd(String toolCallId, String toolName) {
        if (toolCallId != null && openToolCalls.remove(toolCallId)) {
            write(AgentStreamEvent.toolCallEnd(replyId, toolCallId, toolName));
        }
    }

    public void toolResultStart(String toolCallId, String toolName) {
        agentStart();
        if (toolCallId != null && openToolResults.add(toolCallId)) {
            write(AgentStreamEvent.toolResultStart(replyId, toolCallId, toolName));
        }
    }

    public void toolResultTextDelta(String toolCallId, String toolName, String text) {
        toolResultTextDelta(toolCallId, toolName, text, null, null);
    }

    public void toolResultTextDelta(String toolCallId, String toolName, String text, String displayStyle) {
        toolResultTextDelta(toolCallId, toolName, text, displayStyle, null);
    }

    public void toolResultTextDelta(
            String toolCallId, String toolName, String text, String displayStyle, Integer status) {
        if (text == null || text.isBlank()) {
            return;
        }
        toolResultStart(toolCallId, toolName);
        if (toolCallId != null) {
            streamedToolResultIds.add(toolCallId);
        }
        write(AgentStreamEvent.toolResultTextDelta(
                replyId, toolCallId, toolName, text, displayStyle, status));
    }

    public void toolResultEnd(String toolCallId, String toolName, String state) {
        if (toolCallId == null || !openToolResults.remove(toolCallId)) {
            return;
        }
        write(AgentStreamEvent.toolResultEnd(replyId, toolCallId, toolName, state));
    }

    public void toolResultFallbackText(String toolCallId, String toolName, String text) {
        if (toolCallId != null && streamedToolResultIds.contains(toolCallId)) {
            return;
        }
        toolResultTextDelta(toolCallId, toolName, text);
    }

    private void closeTextBlock() {
        if (textBlockOpen.compareAndSet(true, false)) {
            write(AgentStreamEvent.textBlockEnd(replyId, TEXT_BLOCK_ID));
        }
    }

    private void closeOpenBlocks() {
        closeTextBlock();
        if (modelCallOpen.compareAndSet(true, false)) {
            write(AgentStreamEvent.modelCallEnd(replyId, Map.of()));
        }
    }

    private void write(AgentStreamEvent event) {
        AgentStreamSessionSupport.writeAgentStreamEvent(session, event);
    }
}
