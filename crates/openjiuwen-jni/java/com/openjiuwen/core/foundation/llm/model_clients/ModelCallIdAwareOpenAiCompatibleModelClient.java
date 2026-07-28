/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;

import java.util.Map;

/**
 * OpenAI-compatible client that stamps {@code model_call_id}/{@code taskId} on
 * the Before-request LLM log (extension-side, not openjiuwen_src).
 */
public class ModelCallIdAwareOpenAiCompatibleModelClient extends OpenAiCompatibleModelClient {

    public ModelCallIdAwareOpenAiCompatibleModelClient(
            ModelRequestConfig modelConfig, ModelClientConfig modelClientConfig) {
        super(modelConfig, modelClientConfig);
    }

    @Override
    protected Map<String, Object> buildRequestParams(
            Object messages,
            Object tools,
            Double temperature,
            Double topP,
            String model,
            String stop,
            Integer maxTokens,
            boolean stream,
            Map<String, Object> extraKwargs) {
        return ModelCallIdBuildRequestParams.build(
                this, messages, tools, temperature, topP, model, stop, maxTokens, stream, extraKwargs);
    }
}
