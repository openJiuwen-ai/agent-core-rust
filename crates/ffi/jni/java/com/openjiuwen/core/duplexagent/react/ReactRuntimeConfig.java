/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;


import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import java.util.Objects;

/** 端侧 ReAct 智能体使用的模型、系统提示词和流式选项。 */
public final class ReactRuntimeConfig {
    private final ReActAgentConfig reactConfig;
    private final String systemPrompt;
    private final String agentId;
    private final boolean llmStreaming;

    private ReactRuntimeConfig(Builder builder) {
        reactConfig = Objects.requireNonNull(builder.reactConfig, "reactConfig");
        systemPrompt = Objects.requireNonNullElse(builder.systemPrompt, "");
        agentId = builder.agentId;
        llmStreaming = builder.llmStreaming;
    }

    public static Builder builder() { return new Builder(); }
    public ReActAgentConfig getReactConfig() { return reactConfig; }
    public String getSystemPrompt() { return systemPrompt; }
    public String getAgentId() { return agentId; }
    public boolean isLlmStreaming() { return llmStreaming; }

    public static final class Builder {
        private ReActAgentConfig reactConfig;
        private String systemPrompt;
        private String agentId;
        private boolean llmStreaming;

        public Builder reactConfig(ReActAgentConfig value) { reactConfig = value; return this; }
        public Builder systemPrompt(String value) { systemPrompt = value; return this; }
        public Builder agentId(String value) { agentId = value; return this; }
        public Builder llmStreaming(boolean value) { llmStreaming = value; return this; }
        public ReactRuntimeConfig build() { return new ReactRuntimeConfig(this); }
    }
}
