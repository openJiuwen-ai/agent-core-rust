/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.common.task_manager.TaskContext;
import com.openjiuwen.core.foundation.llm.ModelCallIdContext;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Builds OpenAI-compatible request params and emits the framework
 * {@code Before request chat model} log with {@code model_call_id} / {@code taskId}
 * (moved out of openjiuwen_src {@code BaseModelClient}).
 */
public final class ModelCallIdBuildRequestParams {

    private static final ObjectMapper JSON_MAPPER = new ObjectMapper();

    private ModelCallIdBuildRequestParams() {
    }

    public static Map<String, Object> build(
            BaseModelClient client,
            Object messages,
            Object tools,
            Double temperature,
            Double topP,
            String model,
            String stop,
            Integer maxTokens,
            boolean stream,
            Map<String, Object> extraKwargs) {
        var modelConfig = client.modelConfig;
        var modelClientConfig = client.modelClientConfig;

        String resolvedModel = model != null ? model
                : (modelConfig != null ? modelConfig.getModelName() : null);
        if (resolvedModel == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CONFIG_ERROR,
                    "error_msg", "The model cannot be None.");
        }

        List<Map<String, Object>> messagesDict = client.convertMessagesToDict(messages);

        Map<String, Object> params = new LinkedHashMap<>();
        params.put("model", resolvedModel);
        params.put("messages", messagesDict);
        params.put("stream", stream);

        double finalTemp = temperature != null ? temperature
                : (modelConfig != null && modelConfig.getTemperature() != null ? modelConfig.getTemperature() : 0.95);
        params.put("temperature", finalTemp);

        double finalTopP = topP != null ? topP
                : (modelConfig != null && modelConfig.getTopP() != null ? modelConfig.getTopP() : 0.1);
        params.put("top_p", finalTopP);

        Integer finalMaxTokens = maxTokens != null ? maxTokens
                : (modelConfig != null ? modelConfig.getMaxTokens() : null);
        if (finalMaxTokens != null) {
            params.put("max_tokens", finalMaxTokens);
        }

        if (modelConfig != null && modelConfig.getUser() != null) {
            params.put("user", modelConfig.getUser());
        }

        if (modelConfig != null && modelConfig.getSeed() != null) {
            params.put("seed", modelConfig.getSeed());
        }

        String finalStop = stop != null ? stop
                : (modelConfig != null ? modelConfig.getStop() : null);
        if (finalStop != null) {
            params.put("stop", finalStop);
        }

        List<Map<String, Object>> toolsDict = client.convertToolsToDict(tools);
        if (toolsDict != null && !toolsDict.isEmpty()) {
            params.put("tools", toolsDict);
            params.put("tool_choice", "auto");
        }

        String clientName = modelClientConfig != null ? modelClientConfig.getClientProvider() : "unknown";
        String toolsJson;
        String messagesJson;
        try {
            toolsJson = toolsDict != null ? JSON_MAPPER.writeValueAsString(toolsDict) : null;
            messagesJson = JSON_MAPPER.writeValueAsString(messagesDict);
        } catch (Exception ignored) {
            toolsJson = String.valueOf(toolsDict);
            messagesJson = String.valueOf(messagesDict);
        }
        String modelCallId = ModelCallIdContext.get();
        String taskId = TaskContext.getCurrentTaskId();
        Loggers.LLM.info(
                "Before request chat model, LLM request params ready. "
                        + "model_name={}, model_provider={}, model_call_id={}, taskId={}, messages={}, tools={}, "
                        + "temperature={}, top_p={}, max_tokens={}, is_stream={}",
                resolvedModel,
                clientName,
                modelCallId == null || modelCallId.isBlank() ? "-" : modelCallId,
                taskId == null || taskId.isBlank() ? "-" : taskId,
                messagesJson,
                toolsJson,
                finalTemp,
                finalTopP,
                finalMaxTokens,
                stream);

        if (modelConfig != null && modelConfig.getExtraFields() != null) {
            for (var entry : modelConfig.getExtraFields().entrySet()) {
                if (entry.getValue() != null) {
                    params.put(entry.getKey(), entry.getValue());
                }
            }
        }

        Set<String> internalParams = Set.of("parser", "output_parser");
        if (extraKwargs != null) {
            for (var entry : extraKwargs.entrySet()) {
                if (!internalParams.contains(entry.getKey())) {
                    params.put(entry.getKey(), entry.getValue());
                }
            }
        }

        return params;
    }
}
