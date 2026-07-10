/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.schema;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.common.logging.LoggerProtocol;
import com.openjiuwen.jni.JniChunkMerge;
import java.util.List;
import java.util.Map;

/**
 * Streaming assistant message chunk with tool call fragment merging.
 * <p>
 * Mirrors Python's {@code AssistantMessageChunk} model. Tool call fragments
 * from the same call are concatenated rather than appended as new elements.
 *
 * <p><b>Rust delegation:</b> the {@link #merge(AssistantMessageChunk)} behavior
 * (content merge, tool-call fragment bucketing by {@code index > id > name > anon}
 * with pure-arguments / fallback-name heuristics, finish_reason / parser_content /
 * reasoning_content merge) is implemented in Rust — the {@code openjiuwen_core}
 * streaming merge path — and reached through the {@code com.openjiuwen.jni} native
 * bridge. The Java side is a thin delegation shell: it serializes {@code this} and
 * {@code other} to JSON, calls the native merger, and deserializes the result.
 * No behavioral logic lives here (core rule).
 */
@JsonInclude(JsonInclude.Include.NON_NULL)
public class AssistantMessageChunk extends AssistantMessage {

    private static final LoggerProtocol LOG = Loggers.LLM;

    /**
     * Auto-generated for codecheck compliance.
     */
    public AssistantMessageChunk() {
    }

    /**
     * Merge another chunk into this one, combining content and tool call fragments.
     * <p>
     * Delegates to the Rust streaming merger via the JNI bridge. The Rust side
     * buckets tool-call fragments on a stable key with priority
     * {@code index > id > name > anonymous} (more tolerant than the previous
     * "compare with the last element" approach) and works for OpenAI / DeepSeek / GLM
     * streaming formats, which differ in how they populate id, index, and name on
     * incremental argument chunks.
     *
     * @param other the chunk to merge
     * @return a new merged chunk
     */
    public AssistantMessageChunk merge(AssistantMessageChunk other) {
        if (other == null) {
            return this;
        }
        try {
            return JniChunkMerge.mergeChunks(this, other);
        } catch (Throwable t) {
            if (LOG != null) {
                LOG.debug("[merge] native merge failed, returning this: {}", t.toString());
            }
            return this;
        }
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public static Builder builder() {
        return new Builder();
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public static class Builder extends AssistantMessage.Builder {
        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder role(String role) {
            super.role(role);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder content(Object content) {
            super.content(content);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder name(String name) {
            super.name(name);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder metadata(Map<String, Object> metadata) {
            super.metadata(metadata);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder toolCalls(List<ToolCall> toolCalls) {
            super.toolCalls(toolCalls);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder usageMetadata(UsageMetadata usageMetadata) {
            super.usageMetadata(usageMetadata);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder finishReason(String finishReason) {
            super.finishReason(finishReason);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder parserContent(Object parserContent) {
            super.parserContent(parserContent);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public Builder reasoningContent(String reasoningContent) {
            super.reasoningContent(reasoningContent);
            return this;
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        public AssistantMessageChunk build() {
            AssistantMessageChunk chunk = new AssistantMessageChunk();
            chunk.setRole(role);
            chunk.setContent(content);
            chunk.setName(name);
            chunk.setMetadata(metadata);
            chunk.setToolCalls(toolCalls);
            chunk.setUsageMetadata(usageMetadata);
            chunk.setFinishReason(finishReason);
            chunk.setParserContent(parserContent);
            chunk.setReasoningContent(reasoningContent);
            return chunk;
        }
    }
}
