/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Context passed to {@link TaskMatcher} during matching and tool-call assembly.
 */
public class MatchContext {

    private static final int DEFAULT_HISTORY_MESSAGE_LIMIT = 50;

    private final AgentSessionApi session;
    private ModelContext modelContext;
    private final List<String> historyQueries = new ArrayList<>();
    private List<BaseMessage> historyMessages = new ArrayList<>();
    private final Map<String, Object> extra = new HashMap<>();
    private boolean sessionUaAtomicityEnabled;

    public MatchContext(AgentSessionApi session) {
        this.session = session;
    }

    /**
     * Build a match context from session state and the context engine.
     */
    public static MatchContext fromSession(AgentSessionApi session, ContextEngine contextEngine) {
        MatchContext context = new MatchContext(session);
        if (session == null || contextEngine == null) {
            return context;
        }

        String sessionId = session.getSessionId();
        ModelContext modelContext = contextEngine.getContext(null, sessionId);
        context.setModelContext(modelContext);
        if (modelContext == null) {
            return context;
        }

        List<BaseMessage> messages = modelContext.getMessages(DEFAULT_HISTORY_MESSAGE_LIMIT, true);
        context.setHistoryMessages(messages);
        for (BaseMessage message : messages) {
            if (message instanceof UserMessage userMessage) {
                Object content = userMessage.getContent();
                if (content != null) {
                    context.addHistoryQuery(String.valueOf(content));
                }
            }
        }
        return context;
    }

    public AgentSessionApi getSession() {
        return session;
    }

    public String getSessionId() {
        if (!(session != null)) {
            throw new IllegalStateException("getSessionId() returned no value");
        }
        return session.getSessionId();
    }

    public ModelContext getModelContext() {
        return modelContext;
    }

    public void setModelContext(ModelContext modelContext) {
        this.modelContext = modelContext;
    }

    public List<String> getHistoryQueries() {
        return historyQueries;
    }

    public void addHistoryQuery(String query) {
        if (query != null) {
            historyQueries.add(query);
        }
    }

    public List<BaseMessage> getHistoryMessages() {
        return historyMessages;
    }

    public void setHistoryMessages(List<BaseMessage> historyMessages) {
        this.historyMessages = historyMessages != null ? new ArrayList<>(historyMessages) : new ArrayList<>();
    }

    public Map<String, Object> getExtra() {
        return extra;
    }

    public void putExtra(String key, Object value) {
        extra.put(key, value);
    }

    /**
     * When UA atomicity is enabled, matcher input mirrors speculative LLM history assembly.
     */
    public void configureSessionUaAtomicity(boolean enabled) {
        this.sessionUaAtomicityEnabled = enabled;
    }

    public boolean isSessionUaAtomicityEnabled() {
        return sessionUaAtomicityEnabled;
    }

    public String resolveMatchQuery(String currentQuery) {
        if (!sessionUaAtomicityEnabled || currentQuery == null || currentQuery.isBlank()) {
            return currentQuery;
        }
        if (historyMessages.isEmpty()) {
            return currentQuery;
        }
        StringBuilder input = new StringBuilder();
        for (BaseMessage message : historyMessages) {
            appendMatchHistoryLine(input, message);
        }
        input.append("User: ").append(currentQuery).append('\n');
        return input.toString();
    }

    private static void appendMatchHistoryLine(StringBuilder sb, BaseMessage message) {
        if (message instanceof UserMessage userMessage) {
            sb.append("User: ").append(userMessage.getContent()).append('\n');
        } else if (message instanceof AssistantMessage assistantMessage) {
            sb.append("Assistant: ").append(assistantMessage.getContent()).append('\n');
        } else if (message instanceof ToolMessage toolMessage) {
            sb.append("Tool: ").append(toolMessage.getContent()).append('\n');
        }
    else {
        // 其余情况不处理
    }
}

    public String getLastUserMessage() {
        if (historyMessages.isEmpty()) {
            throw new IllegalStateException("getLastUserMessage() returned no value");
        }
        for (int i = historyMessages.size() - 1; i >= 0; i--) {
            BaseMessage message = historyMessages.get(i);
            if (message instanceof UserMessage userMessage && userMessage.getContent() != null) {
                return String.valueOf(userMessage.getContent());
            }
        }
        throw new IllegalStateException("getLastUserMessage() returned no value");
    }

    /**
     * Build a short conversation summary for matcher parameter assembly.
     */
    public String getConversationSummary(int maxMessages) {
        if (maxMessages <= 0 || historyMessages.isEmpty()) {
            return "";
        }
        StringBuilder summary = new StringBuilder();
        int count = 0;
        for (BaseMessage message : historyMessages) {
            if (count >= maxMessages) {
                break;
            }
            if (message instanceof UserMessage userMessage) {
                summary.append("User: ").append(userMessage.getContent()).append('\n');
            } else if (message instanceof AssistantMessage assistantMessage) {
                summary.append("Assistant: ").append(assistantMessage.getContent()).append('\n');
            }
            else {
                // 其余情况不处理
            }
            count++;
        }
        return summary.toString();
    }
}
