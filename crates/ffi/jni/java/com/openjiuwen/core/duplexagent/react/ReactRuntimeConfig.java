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
    private final boolean enableSessionCheckpoint;

    private ReactRuntimeConfig(Builder builder) {
        reactConfig = Objects.requireNonNull(builder.reactConfig, "reactConfig");
        systemPrompt = Objects.requireNonNullElse(builder.systemPrompt, "");
        agentId = builder.agentId;
        llmStreaming = builder.llmStreaming;
        enableSessionCheckpoint = builder.enableSessionCheckpoint;
    }

    public static Builder builder() { return new Builder(); }
    public ReActAgentConfig getReactConfig() { return reactConfig; }
    public String getSystemPrompt() { return systemPrompt; }
    public String getAgentId() { return agentId; }
    public boolean isLlmStreaming() { return llmStreaming; }
    /** 是否使用会话检查点恢复已提交的双工历史。 */
    public boolean isSessionCheckpointEnabled() { return enableSessionCheckpoint; }

    public static final class Builder {
        private ReActAgentConfig reactConfig;
        private String systemPrompt;
        private String agentId;
        private boolean llmStreaming;
        private boolean enableSessionCheckpoint;

        public Builder reactConfig(ReActAgentConfig value) { reactConfig = value; return this; }
        public Builder systemPrompt(String value) { systemPrompt = value; return this; }
        public Builder agentId(String value) { agentId = value; return this; }
        public Builder llmStreaming(boolean value) { llmStreaming = value; return this; }
        /**
         * 启用跨实例历史恢复，默认关闭。同一作用域同时只允许一个写入实例。
         * 关闭智能体保留已提交历史，调用 releaseSession 清除历史。不会重启在途工具。
         */
        public Builder enableSessionCheckpoint(boolean value) {
            enableSessionCheckpoint = value;
            return this;
        }
        public ReactRuntimeConfig build() { return new ReactRuntimeConfig(this); }
    }
}
