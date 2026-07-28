/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.openjiuwen.core.foundation.llm.Model;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;

/**
 * Replaces built-in model client factories with variants that stamp
 * {@code model_call_id}/{@code taskId} on Before-request logs.
 */
public final class ModelCallIdObservabilityRegistrar {

    private static volatile boolean registered;

    private ModelCallIdObservabilityRegistrar() {
    }

    public static synchronized void ensureRegistered() {
        if (registered) {
            return;
        }
        DefaultModelClientFactories.ensureRegistered();
        Model.registerFactory(factory("OpenAI", ModelCallIdAwareOpenAiCompatibleModelClient::new));
        Model.registerFactory(factory("OpenRouter", ModelCallIdAwareOpenAiCompatibleModelClient::new));
        Model.registerFactory(factory("SiliconFlow", ModelCallIdAwareOpenAiCompatibleModelClient::new));
        Model.registerFactory(factory("DashScope", ModelCallIdAwareDashScopeModelClient::new));
        Model.registerFactory(factory("InferenceAffinity", ModelCallIdAwareInferenceAffinityModelClient::new));
        Model.registerFactory(factory("inference_affinity", ModelCallIdAwareInferenceAffinityModelClient::new));
        registered = true;
    }

    @FunctionalInterface
    private interface ClientCtor {
        BaseModelClient create(ModelRequestConfig modelConfig, ModelClientConfig clientConfig);
    }

    private static Model.ModelClientFactory factory(String providerName, ClientCtor ctor) {
        return new Model.ModelClientFactory() {
            @Override
            public String providerName() {
                return providerName;
            }

            @Override
            public BaseModelClient create(ModelRequestConfig modelConfig, ModelClientConfig clientConfig) {
                return ctor.create(modelConfig, clientConfig);
            }
        };
    }
}
