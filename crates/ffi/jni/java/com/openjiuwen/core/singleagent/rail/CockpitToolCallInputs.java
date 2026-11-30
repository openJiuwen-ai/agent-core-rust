/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.rail;

import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import lombok.Data;
import lombok.EqualsAndHashCode;
import lombok.NoArgsConstructor;

import java.util.Map;

/**
 * Extension {@link ToolCallInputs} carrying MCP request/response {@code _meta}.
 */
@Data
@NoArgsConstructor
@EqualsAndHashCode(callSuper = true)
public class CockpitToolCallInputs extends ToolCallInputs {

    /** Outbound MCP {@code _meta}, e.g. {@code Map.of("session", sessionMap)}. */
    private Map<String, Object> toolRequestMeta;

    /** Inbound MCP {@code _meta} from server response. */
    private Map<String, Object> toolResponseMeta;

    public static CockpitToolCallInputs from(ToolCall toolCall) {
        CockpitToolCallInputs inputs = new CockpitToolCallInputs();
        inputs.setToolCall(toolCall);
        inputs.setToolName(toolCall != null ? toolCall.getName() : "");
        inputs.setToolArgs(toolCall != null ? toolCall.getArguments() : null);
        return inputs;
    }

    public static CockpitToolCallInputsBuilder cockpitBuilder() {
        return new CockpitToolCallInputsBuilder();
    }

    public static class CockpitToolCallInputsBuilder {
        private ToolCall toolCall;
        private String toolName = "";
        private Object toolArgs;
        private Object toolResult;
        private ToolMessage toolMsg;
        private Map<String, Object> toolRequestMeta;
        private Map<String, Object> toolResponseMeta;

        public CockpitToolCallInputsBuilder toolCall(ToolCall toolCall) {
            this.toolCall = toolCall;
            return this;
        }

        public CockpitToolCallInputsBuilder toolName(String toolName) {
            this.toolName = toolName;
            return this;
        }

        public CockpitToolCallInputsBuilder toolArgs(Object toolArgs) {
            this.toolArgs = toolArgs;
            return this;
        }

        public CockpitToolCallInputsBuilder toolResult(Object toolResult) {
            this.toolResult = toolResult;
            return this;
        }

        public CockpitToolCallInputsBuilder toolMsg(ToolMessage toolMsg) {
            this.toolMsg = toolMsg;
            return this;
        }

        public CockpitToolCallInputsBuilder toolRequestMeta(Map<String, Object> toolRequestMeta) {
            this.toolRequestMeta = toolRequestMeta;
            return this;
        }

        public CockpitToolCallInputsBuilder toolResponseMeta(Map<String, Object> toolResponseMeta) {
            this.toolResponseMeta = toolResponseMeta;
            return this;
        }

        public CockpitToolCallInputs build() {
            CockpitToolCallInputs inputs = new CockpitToolCallInputs();
            inputs.setToolCall(toolCall);
            inputs.setToolName(toolName);
            inputs.setToolArgs(toolArgs);
            inputs.setToolResult(toolResult);
            inputs.setToolMsg(toolMsg);
            inputs.setToolRequestMeta(toolRequestMeta);
            inputs.setToolResponseMeta(toolResponseMeta);
            return inputs;
        }
    }
}
