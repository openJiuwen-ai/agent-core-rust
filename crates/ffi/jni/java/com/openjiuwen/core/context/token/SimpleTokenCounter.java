/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context.token;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.jni.JniTokenCounter;

import java.util.List;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * A simple token counter that estimates token count based on character length.
 *
 * <p>This is a fallback implementation when tiktoken is not available. It uses
 * a heuristic of CJK chars * 8 + others, /4 (similar to tiktoken's cl100k_base
 * encoding) plus overhead tokens for message framing.
 *
 * <p>The heuristic and the message/tool framing are implemented in Rust
 * ({@code jni_token_counter.rs}) and exposed via {@link JniTokenCounter}; this
 * class is a thin delegation glue layer (core rule: Rust implements behaviour,
 * Java is a thin delegation glue layer). Messages/tools cross the boundary as
 * SNAKE_CASE JSON so the Rust {@code BaseMessage}/{@code ToolInfo} serde models
 * deserialize them verbatim.
 */
public class SimpleTokenCounter extends TokenCounter {

    private static final ObjectMapper MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE);

    private final String model;

    /**
     * Construct with the default model name.
     */
    public SimpleTokenCounter() {
        this("gpt-4");
    }

    /**
     * Construct with a specific model name.
     *
     * @param model the model name (retained for API parity; the heuristic is model-agnostic)
     */
    public SimpleTokenCounter(String model) {
        this.model = model;
    }

    @Override
    public int count(String text, String model) {
        return JniTokenCounter.nativeCount(text != null ? text : "");
    }

    @Override
    public int countMessages(List<BaseMessage> messages, String model) {
        if (messages == null || messages.isEmpty()) {
            return 0;
        }
        return JniTokenCounter.nativeCountMessages(toJson(messages));
    }

    @Override
    public int countTools(List<ToolInfo> tools, String model) {
        if (tools == null || tools.isEmpty()) {
            return 0;
        }
        return JniTokenCounter.nativeCountTools(toJson(tools));
    }

    private static String toJson(Object value) {
        try {
            return MAPPER.writeValueAsString(value);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "SimpleTokenCounter serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }
}
