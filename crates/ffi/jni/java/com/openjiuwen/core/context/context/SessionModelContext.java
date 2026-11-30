/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context.context;

import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.openjiuwen.core.context.ContextStats;
import com.openjiuwen.core.context.ContextWindow;
import com.openjiuwen.core.context.JniModelContext;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.context.OffloadCapableContext;
import com.openjiuwen.core.context.StatefulContext;
import com.openjiuwen.core.context.processor.ContextProcessor;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniContextEngine;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Core {@link ModelContext} backed by a Rust {@code ModelContext} via JNI.
 *
 * <p>The message buffer, processors, and context-window logic all live in the
 * Rust {@code ContextEngine} (created in the constructor via
 * {@link JniContextEngine}). This class is a thin delegation glue layer (core
 * rule: Rust implements behaviour, Java is a thin delegation glue layer) that
 * builds a Rust-backed context and forwards the abstract {@link ModelContext}
 * operations to it through {@link JniModelContext}.
 *
 * <p>{@code getMessages} round-trips through Rust and reconstructs the concrete
 * Java message subtype ({@link ToolMessage}/{@link AssistantMessage}/
 * {@link UserMessage}/{@link SystemMessage}) from each message's {@code role},
 * so that {@code instanceof} checks and subclass-specific fields
 * ({@code tool_call_id}, {@code tool_calls}, {@code metadata}) survive the
 * boundary. All other operations delegate verbatim to the Rust context.
 *
 * <p>Mirrors Python's {@code SessionModelContext} surface; the offload/stateful
 * hooks are present for API parity and are no-ops until the Rust offload path
 * is exercised.
 */
public class SessionModelContext extends ModelContext implements StatefulContext, OffloadCapableContext {

    private static final ObjectMapper MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE)
            .configure(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false);

    private final JniModelContext delegate;
    private final TokenCounter tokenCounter;
    private final String contextId;
    private final String sessionId;
    // The owning Session reference. agent-core-java's SessionModelContext is
    // constructed with a Session and exposes it via sessionRef(); the duplex
    // layer (rust ua_commit_helper maybe_persist_checkpoint) reads it to persist UA/TA
    // checkpoint state. This Rust-backed shell is built via JniContextEngine
    // (no Session crosses the boundary), so the field stays null and
    // sessionRef() returns null — the duplex consumer short-circuits on null
    // (skips the checkpoint), so compile + main flow are unaffected; only the
    // transparent checkpoint-persist optimization is inert until the Rust
    // context learns to carry the Session.
    private final Session sessionRef = null;

    /**
     * Create a Rust-backed session model context.
     *
     * @param contextId      the context identifier
     * @param sessionId      the session identifier
     * @param config         the context engine config (serialised to Rust)
     * @param historyMessages initial history messages (may be empty)
     * @param processors      context processors (may be empty)
     * @param tokenCounter    the token counter (retained for Java access; the Rust
     *                        context degrades token stats when it cannot cross)
     */
    public SessionModelContext(
            String contextId,
            String sessionId,
            ContextEngineConfig config,
            List<BaseMessage> historyMessages,
            List<ContextProcessor> processors,
            TokenCounter tokenCounter) {
        this.contextId = contextId;
        this.sessionId = sessionId;
        this.tokenCounter = tokenCounter;
        // Build the Rust ContextEngine + ModelContext, then delegate to a
        // JniModelContext holding the returned context handle.
        String engineHandle = JniContextEngine.create(config);
        // The Rust ContextEngine ignores the token counter (token-based windowing is
        // not implemented; truncation is message-count based), and SimpleTokenCounter
        // has no Jackson bean properties - serializing it throws. Pass null so the
        // Rust side receives "null" (which it ignores) while this object still
        // exposes the real counter via tokenCounter().
        String ctxHandle = JniContextEngine.createContext(new JniContextEngine.ContextCreateSpec(
                engineHandle, contextId, sessionId, processors, historyMessages, null));
        this.delegate = new JniModelContext(ctxHandle);
    }

    @Override
    public List<BaseMessage> getMessages(Integer size, boolean withHistory) {
        // Round-trip through Rust and rehydrate concrete subtypes by role so
        // `instanceof` checks and subclass fields survive the boundary.
        String json = JniContextEngine.nativeContextGetMessages(delegate.getContextHandle());
        List<BaseMessage> all = parseTypedMessages(json);
        if (size == null || size >= all.size()) {
            return all;
        }
        // Recent-N in original (chronological) order.
        int from = all.size() - size;
        return new ArrayList<>(all.subList(from, all.size()));
    }

    private static List<BaseMessage> parseTypedMessages(String json) {
        List<BaseMessage> result = new ArrayList<>();
        if (json == null || json.isEmpty() || "null".equals(json)) {
            return result;
        }
        try {
            JsonNode root = MAPPER.readTree(json);
            if (root == null || !root.isArray()) {
                return result;
            }
            for (JsonNode node : root) {
                String role = node.hasNonNull("role") ? node.get("role").asText() : "";
                result.add(MAPPER.treeToValue(node, classForRole(role)));
            }
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "SessionModelContext getMessages parse failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
        return result;
    }

    private static Class<? extends BaseMessage> classForRole(String role) {
        if (role == null) {
            return BaseMessage.class;
        }
        switch (role) {
            case "tool":
                return ToolMessage.class;
            case "assistant":
                return AssistantMessage.class;
            case "user":
                return UserMessage.class;
            case "system":
                return SystemMessage.class;
            default:
                return BaseMessage.class;
        }
    }

    @Override
    public int size() {
        return delegate.size();
    }

    @Override
    public void setMessages(List<BaseMessage> messages, boolean withHistory) {
        delegate.setMessages(messages, withHistory);
    }

    @Override
    public List<BaseMessage> popMessages(int size, boolean withHistory) {
        return delegate.popMessages(size, withHistory);
    }

    @Override
    public void clearMessages(boolean withHistory) {
        delegate.clearMessages(withHistory);
    }

    @Override
    public List<BaseMessage> addMessages(List<BaseMessage> messages) {
        return delegate.addMessages(messages);
    }

    @Override
    public ContextWindow getContextWindow(
            List<BaseMessage> systemMessages,
            List<ToolInfo> tools,
            Integer windowSize,
            Integer dialogueRound,
            Map<String, Object> kwargs) {
        return delegate.getContextWindow(systemMessages, tools, windowSize, dialogueRound, kwargs);
    }

    @Override
    public ContextStats statistic() {
        return delegate.statistic();
    }

    @Override
    public String sessionId() {
        return delegate.sessionId();
    }

    /**
     * Return the owning {@link Session}, or {@code null} if none is bound.
     * <p>Agent-core-java constructs this context with a Session; the
     * Rust-backed shell does not (the Session never crosses the JNI
     * boundary), so this returns {@code null}. Consumers must null-check
     * (rust {@code ua_commit_helper} does — it skips checkpoint persist
     * on null). Mirrors {@code com.openjiuwen.core.context.context.SessionModelContext#sessionRef()}.
     */
    public Session sessionRef() {
        return sessionRef;
    }

    @Override
    public String contextId() {
        return delegate.contextId();
    }

    @Override
    public TokenCounter tokenCounter() {
        return tokenCounter;
    }

    @Override
    public Tool reloaderTool() {
        return null;
    }

    // --- StatefulContext (API parity; not exercised on the Rust path) ---

    @Override
    public Map<String, Object> saveState() {
        return null;
    }

    @Override
    public void loadState(Map<String, Object> state) {
        // No-op: the Rust context owns message state.
    }

    // --- OffloadCapableContext (API parity; not exercised on the Rust path) ---

    @Override
    public void offloadMessages(String offloadHandle, List<BaseMessage> messages) {
        // No-op: the Rust offload path is not yet wired through JNI.
    }
}
