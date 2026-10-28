/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.SessionHistoryLoader;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.GatedToolBargeCancelSupport;
import com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressQueryFormatter;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;

import java.util.List;
import java.util.Map;

/**
 * Runtime configuration for the rust react loop (model, prompt, iterations, context).
 */
public final class ReactRuntimeConfig {

    private final ReActAgentConfig reactConfig;
    private final String systemPrompt;
    private final String backgroundCompletionSystemPrompt;
    private final String remoteDelegationProgressSystemPrompt;
    private final BackgroundCompletionQueryFormatter backgroundCompletionQueryFormatter;
    private final InFlightSyntheticTaFormatter inFlightSyntheticTaFormatter;
    private final GatedToolBargeCancelSupport.Handler gatedBargeCancelHandler;
    private final RemoteDelegationProgressQueryFormatter remoteDelegationProgressQueryFormatter;
    private final McpAsyncTaskProgressQueryFormatter mcpAsyncTaskProgressQueryFormatter;
    private final Map<String, Object> backgroundCompletionPolicy;
    private final List<ContextEngine.ProcessorSpec> contextProcessors;
    private final List<BaseMessage> historyMessages;
    private final String agentId;
    private final SessionHistoryLoader sessionHistoryLoader;
    private final boolean llmStreaming;

    public ReactRuntimeConfig(ReActAgentConfig reactConfig, String systemPrompt) {
        this(reactConfig, systemPrompt, null, null);
    }

    public ReactRuntimeConfig(
            ReActAgentConfig reactConfig,
            String systemPrompt,
            List<ContextEngine.ProcessorSpec> contextProcessors,
            List<BaseMessage> historyMessages) {
        this(Builder.fromLegacy(reactConfig, systemPrompt, contextProcessors, historyMessages));
    }

    private ReactRuntimeConfig(Builder builder) {
        this.reactConfig = builder.reactConfig;
        this.systemPrompt = builder.systemPrompt != null ? builder.systemPrompt : "";
        this.backgroundCompletionSystemPrompt = builder.backgroundCompletionSystemPrompt;
        this.remoteDelegationProgressSystemPrompt = builder.remoteDelegationProgressSystemPrompt;
        this.backgroundCompletionQueryFormatter = builder.backgroundCompletionQueryFormatter != null
                ? builder.backgroundCompletionQueryFormatter
                : BackgroundCompletionQueryFormatter.DEFAULT;
        this.inFlightSyntheticTaFormatter = builder.inFlightSyntheticTaFormatter != null
                ? builder.inFlightSyntheticTaFormatter
                : InFlightSyntheticTaFormatter.DEFAULT;
        this.gatedBargeCancelHandler = builder.gatedBargeCancelHandler;
        this.remoteDelegationProgressQueryFormatter = builder.remoteDelegationProgressQueryFormatter != null
                ? builder.remoteDelegationProgressQueryFormatter
                : RemoteDelegationProgressQueryFormatter.DEFAULT;
        this.mcpAsyncTaskProgressQueryFormatter = builder.mcpAsyncTaskProgressQueryFormatter != null
                ? builder.mcpAsyncTaskProgressQueryFormatter
                : McpAsyncTaskProgressQueryFormatter.DEFAULT;
        this.backgroundCompletionPolicy = builder.backgroundCompletionPolicy;
        this.contextProcessors = builder.contextProcessors;
        this.historyMessages = builder.historyMessages;
        this.agentId = builder.agentId;
        this.sessionHistoryLoader = builder.sessionHistoryLoader;
        this.llmStreaming = builder.llmStreaming;
    }

    public static Builder builder() {
        return new Builder();
    }

    public ReActAgentConfig getReactConfig() {
        return reactConfig;
    }

    public String getSystemPrompt() {
        return systemPrompt;
    }

    public String getBackgroundCompletionSystemPrompt() {
        return backgroundCompletionSystemPrompt;
    }

    public String getRemoteDelegationProgressSystemPrompt() {
        return remoteDelegationProgressSystemPrompt;
    }

    public BackgroundCompletionQueryFormatter getBackgroundCompletionQueryFormatter() {
        return backgroundCompletionQueryFormatter;
    }

    public InFlightSyntheticTaFormatter getInFlightSyntheticTaFormatter() {
        return inFlightSyntheticTaFormatter;
    }

    /** Optional; null means barge gated-cancel is not installed. */
    public GatedToolBargeCancelSupport.Handler getGatedBargeCancelHandler() {
        return gatedBargeCancelHandler;
    }

    public RemoteDelegationProgressQueryFormatter getRemoteDelegationProgressQueryFormatter() {
        return remoteDelegationProgressQueryFormatter;
    }

    public McpAsyncTaskProgressQueryFormatter getMcpAsyncTaskProgressQueryFormatter() {
        return mcpAsyncTaskProgressQueryFormatter;
    }

    /**
     * Typed view over the raw {@code background_completion} map — parses
     * {@code tool_exposure}/{@code max_iterations}/{@code result_delivery}/
     * {@code commit_target}/{@code mcp_terminal_mode}/{@code ignore_working_progress}.
     * Mirrors the extension {@code BackgroundCompletionPolicy} surface so demo
     * code can query round capabilities. Never null (DEFAULT when unset).
     */
    public BackgroundCompletionPolicy getBackgroundCompletionPolicy() {
        return BackgroundCompletionPolicy.fromMap(backgroundCompletionPolicy);
    }

    /**
     * Raw nested map ({@code tool_exposure}/{@code max_iterations}/{@code result_delivery})
     * for the JNI wire blob — Rust parses it itself; do not use in new Java code.
     */
    public Map<String, Object> getBackgroundCompletionPolicyMap() {
        return backgroundCompletionPolicy;
    }

    public List<ContextEngine.ProcessorSpec> getContextProcessors() {
        return contextProcessors;
    }

    /**
     * Static history for tests only; production cross-session seed uses {@link #getSessionHistoryLoader()}.
     */
    public List<BaseMessage> getHistoryMessages() {
        return historyMessages;
    }

    public String getAgentId() {
        return agentId;
    }

    public SessionHistoryLoader getSessionHistoryLoader() {
        return sessionHistoryLoader;
    }

    /** When true, {@link ReactLoop} prefers {@code model.stream()} and enables agent-event streaming. */
    public boolean isLlmStreaming() {
        return llmStreaming;
    }

    public static final class Builder {

        private ReActAgentConfig reactConfig;
        private String systemPrompt = "";
        private String backgroundCompletionSystemPrompt;
        private String remoteDelegationProgressSystemPrompt;
        private BackgroundCompletionQueryFormatter backgroundCompletionQueryFormatter;
        private InFlightSyntheticTaFormatter inFlightSyntheticTaFormatter;
        private GatedToolBargeCancelSupport.Handler gatedBargeCancelHandler;
        private RemoteDelegationProgressQueryFormatter remoteDelegationProgressQueryFormatter;
        private McpAsyncTaskProgressQueryFormatter mcpAsyncTaskProgressQueryFormatter;
        private Map<String, Object> backgroundCompletionPolicy;
        private List<ContextEngine.ProcessorSpec> contextProcessors;
        private List<BaseMessage> historyMessages;
        private String agentId;
        private SessionHistoryLoader sessionHistoryLoader;
        private boolean llmStreaming;

        private Builder() {
        }

        private static Builder fromLegacy(
                ReActAgentConfig reactConfig,
                String systemPrompt,
                List<ContextEngine.ProcessorSpec> contextProcessors,
                List<BaseMessage> historyMessages) {
            return new Builder()
                    .reactConfig(reactConfig)
                    .systemPrompt(systemPrompt)
                    .contextProcessors(contextProcessors)
                    .historyMessages(historyMessages);
        }

        public Builder reactConfig(ReActAgentConfig reactConfig) {
            this.reactConfig = reactConfig;
            return this;
        }

        public Builder systemPrompt(String systemPrompt) {
            this.systemPrompt = systemPrompt;
            return this;
        }

        public Builder backgroundCompletionSystemPrompt(String backgroundCompletionSystemPrompt) {
            this.backgroundCompletionSystemPrompt = backgroundCompletionSystemPrompt;
            return this;
        }

        public Builder remoteDelegationProgressSystemPrompt(String remoteDelegationProgressSystemPrompt) {
            this.remoteDelegationProgressSystemPrompt = remoteDelegationProgressSystemPrompt;
            return this;
        }

        public Builder backgroundCompletionQueryFormatter(
                BackgroundCompletionQueryFormatter backgroundCompletionQueryFormatter) {
            this.backgroundCompletionQueryFormatter = backgroundCompletionQueryFormatter;
            return this;
        }

        public Builder inFlightSyntheticTaFormatter(InFlightSyntheticTaFormatter inFlightSyntheticTaFormatter) {
            this.inFlightSyntheticTaFormatter = inFlightSyntheticTaFormatter;
            return this;
        }

        public Builder gatedBargeCancelHandler(GatedToolBargeCancelSupport.Handler gatedBargeCancelHandler) {
            this.gatedBargeCancelHandler = gatedBargeCancelHandler;
            return this;
        }

        public Builder remoteDelegationProgressQueryFormatter(
                RemoteDelegationProgressQueryFormatter remoteDelegationProgressQueryFormatter) {
            this.remoteDelegationProgressQueryFormatter = remoteDelegationProgressQueryFormatter;
            return this;
        }

        public Builder mcpAsyncTaskProgressQueryFormatter(
                McpAsyncTaskProgressQueryFormatter mcpAsyncTaskProgressQueryFormatter) {
            this.mcpAsyncTaskProgressQueryFormatter = mcpAsyncTaskProgressQueryFormatter;
            return this;
        }

        public Builder backgroundCompletionPolicy(Map<String, Object> backgroundCompletionPolicy) {
            this.backgroundCompletionPolicy = backgroundCompletionPolicy;
            return this;
        }

        /**
         * Apply a JSON / map policy ({@code tool_exposure}/{@code max_iterations}/
         * {@code result_delivery}); stored raw and passed through to rust, which
         * parses and validates it. {@code null} or non-map values keep the
         * current builder state.
         */
        public Builder backgroundCompletion(Object policyMap) {
            if (policyMap instanceof Map<?, ?> rawMap) {
                Map<String, Object> map = new java.util.LinkedHashMap<>();
                rawMap.forEach((key, value) -> map.put(String.valueOf(key), value));
                this.backgroundCompletionPolicy = map;
            }
            return this;
        }

        /** Copy fields from an existing config (for demo SPI overlays). */
        public Builder mergeFrom(ReactRuntimeConfig other) {
            if (other == null) {
                return this;
            }
            this.reactConfig = other.reactConfig;
            this.systemPrompt = other.systemPrompt;
            this.backgroundCompletionSystemPrompt = other.backgroundCompletionSystemPrompt;
            this.remoteDelegationProgressSystemPrompt = other.remoteDelegationProgressSystemPrompt;
            this.backgroundCompletionQueryFormatter = other.backgroundCompletionQueryFormatter;
            this.inFlightSyntheticTaFormatter = other.inFlightSyntheticTaFormatter;
            this.gatedBargeCancelHandler = other.gatedBargeCancelHandler;
            this.remoteDelegationProgressQueryFormatter = other.remoteDelegationProgressQueryFormatter;
            this.mcpAsyncTaskProgressQueryFormatter = other.mcpAsyncTaskProgressQueryFormatter;
            this.backgroundCompletionPolicy = other.backgroundCompletionPolicy;
            this.contextProcessors = other.contextProcessors;
            this.historyMessages = other.historyMessages;
            this.agentId = other.agentId;
            this.sessionHistoryLoader = other.sessionHistoryLoader;
            this.llmStreaming = other.llmStreaming;
            return this;
        }

        public Builder contextProcessors(List<ContextEngine.ProcessorSpec> contextProcessors) {
            this.contextProcessors = contextProcessors;
            return this;
        }

        public Builder historyMessages(List<BaseMessage> historyMessages) {
            this.historyMessages = historyMessages;
            return this;
        }

        public Builder agentId(String agentId) {
            this.agentId = agentId;
            return this;
        }

        public Builder sessionHistoryLoader(SessionHistoryLoader sessionHistoryLoader) {
            this.sessionHistoryLoader = sessionHistoryLoader;
            return this;
        }

        public Builder llmStreaming(boolean llmStreaming) {
            this.llmStreaming = llmStreaming;
            return this;
        }

        public ReactRuntimeConfig build() {
            if (reactConfig == null) {
                throw new IllegalStateException("reactConfig is required");
            }
            return new ReactRuntimeConfig(this);
        }
    }
}
