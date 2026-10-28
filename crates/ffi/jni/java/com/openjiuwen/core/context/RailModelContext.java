/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * In-memory {@link ModelContext} handed to Java rails during a JNI callback
 * dispatch.
 *
 * <p>Why this exists: pure Java keeps ONE {@code AgentCallbackContext} alive for
 * a whole invoke and calls {@code ctx.setContext(context)} once (agent-core-java
 * {@code ReActAgent}), so BEFORE_/AFTER_MODEL_CALL rails both see the live
 * transcript. The JNI bridge instead builds an ephemeral Java ctx per dispatch
 * and never set {@code context} at all, so every rail branch guarded by
 * {@code ctx.getContext() == null} silently returned — notably
 * {@code NaviPoiSelectionRail.afterModelCall}, which is what produces the navi
 * {@code input_required} checkpoint.
 *
 * <p>Rust owns the real {@code ModelContext} behind {@code &mut} and cannot
 * lend it across the JNI boundary, so the transcript travels as a snapshot:
 * Rust serializes the messages into the dispatch call, rails read and mutate
 * this buffer, and {@code JniDuplexReActAgent.serializeRailWriteback} ships the
 * mutated list back under {@code context_messages} for Rust to apply onto the
 * live context — the same snapshot-and-writeback shape already used for
 * {@code inputs}.
 *
 * <p>Only the transcript surface is backed ({@code size}/{@code getMessages}/
 * {@code setMessages}/{@code addMessages}/{@code popMessages}/
 * {@code clearMessages}/{@code sessionId}/{@code contextId}). Window building,
 * statistics, token counting and the reloader tool live in the Rust
 * ContextEngine and are not reachable from a rail callback; they degrade the
 * same way {@link JniModelContext} degrades {@code tokenCounter}.
 */
public final class RailModelContext extends ModelContext {

    private final List<BaseMessage> messages;
    private final String sessionId;
    private final String contextId;
    private boolean mutated;

    public RailModelContext(List<BaseMessage> messages, String sessionId, String contextId) {
        this.messages = messages == null ? new ArrayList<>() : new ArrayList<>(messages);
        this.sessionId = sessionId == null ? "" : sessionId;
        this.contextId = contextId == null ? "" : contextId;
    }

    /** True once a rail replaced/appended/removed messages (writeback gate). */
    public boolean isMutated() {
        return mutated;
    }

    /** Current transcript, for {@code serializeRailWriteback}. */
    public List<BaseMessage> snapshot() {
        return new ArrayList<>(messages);
    }

    @Override
    public int size() {
        return messages.size();
    }

    @Override
    public List<BaseMessage> getMessages(Integer size, boolean withHistory) {
        if (size == null || size >= messages.size()) {
            return new ArrayList<>(messages);
        }
        if (size <= 0) {
            return new ArrayList<>();
        }
        // Recent-N in chronological order (matches JniModelContext).
        return new ArrayList<>(messages.subList(messages.size() - size, messages.size()));
    }

    @Override
    public void setMessages(List<BaseMessage> updated, boolean withHistory) {
        messages.clear();
        if (updated != null) {
            messages.addAll(updated);
        }
        mutated = true;
    }

    @Override
    public List<BaseMessage> popMessages(int size, boolean withHistory) {
        if (size <= 0 || messages.isEmpty()) {
            return new ArrayList<>();
        }
        int count = Math.min(size, messages.size());
        List<BaseMessage> removed = new ArrayList<>(messages.subList(0, count));
        messages.subList(0, count).clear();
        mutated = true;
        return removed;
    }

    @Override
    public void clearMessages(boolean withHistory) {
        if (!messages.isEmpty()) {
            messages.clear();
            mutated = true;
        }
    }

    @Override
    public List<BaseMessage> addMessages(List<BaseMessage> added) {
        if (added != null && !added.isEmpty()) {
            messages.addAll(added);
            mutated = true;
        }
        return new ArrayList<>(messages);
    }

    @Override
    public ContextWindow getContextWindow(
            List<BaseMessage> systemMessages,
            List<ToolInfo> tools,
            Integer windowSize,
            Integer dialogueRound,
            Map<String, Object> kwargs) {
        // Window assembly (processors, offload, token budget) belongs to the
        // Rust ContextEngine; a rail callback only ever inspects the transcript.
        ContextWindow window = new ContextWindow();
        window.setSystemMessages(systemMessages == null ? new ArrayList<>() : new ArrayList<>(systemMessages));
        window.setContextMessages(new ArrayList<>(messages));
        return window;
    }

    @Override
    public ContextStats statistic() {
        return new ContextStats();
    }

    @Override
    public String sessionId() {
        return sessionId;
    }

    @Override
    public String contextId() {
        return contextId;
    }

    @Override
    public TokenCounter tokenCounter() {
        return null;
    }

    @Override
    public Tool reloaderTool() {
        return null;
    }
}
