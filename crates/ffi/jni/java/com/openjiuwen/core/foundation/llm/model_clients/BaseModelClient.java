/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.security.SslUtils;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.AudioGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;

import com.fasterxml.jackson.databind.ObjectMapper;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.math.BigDecimal;
import java.math.RoundingMode;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * 大模型客户端抽象基类。
 *
 * <p>子类需实现对话、流式对话、图片生成、语音合成、视频生成五个入口。
 * 本类统一提供配置校验、HTTP 客户端构建、消息与工具格式转换、请求参数组装，
 * 使各厂商实现只需关注自身协议的差异部分。
 */
public abstract class BaseModelClient {

    private static final Logger LOG = LoggerFactory.getLogger(BaseModelClient.class);
    private static final ObjectMapper JSON_MAPPER = new ObjectMapper();

    /** 模型参数配置（温度、top_p、模型名等）。 */
    protected final ModelRequestConfig modelConfig;

    /** 客户端配置（密钥、接入地址、超时、证书等）。 */
    protected final ModelClientConfig modelClientConfig;

    /** 配置是否已校验；保证 {@link #ensureValidated()} 只真正校验一次。 */
    private boolean validated;

    /**
     * 构造客户端。子类应在自身构造器末尾调用 {@link #ensureValidated()} 完成校验。
     *
     * @param modelConfig       模型参数配置
     * @param modelClientConfig 客户端配置
     */
    protected BaseModelClient(ModelRequestConfig modelConfig, ModelClientConfig modelClientConfig) {
        this.modelConfig = modelConfig;
        this.modelClientConfig = modelClientConfig;
    }

    /**
     * 校验配置：构造器里不能调用可被子类覆写的方法（G.OBJ.02），所以校验从构造器
     * 挪到构造完成之后——由工厂或具体客户端在构造尾部调用一次，重复调用无副作用。
     *
     * @throws com.openjiuwen.core.common.exception.BaseError 配置非法时抛出
     */
    protected final void ensureValidated() {
        if (validated) {
            return;
        }
        validateConfig();
        validated = true;
    }

    /**
     * 返回用于错误提示的客户端名称，默认取类名。
     *
     * @return 客户端名称
     */
    protected String getClientName() {
        return getClass().getSimpleName();
    }

    /**
     * 校验必填配置项。子类可覆写以补充自身要求。
     */
    protected void validateConfig() {
        String clientName = getClientName();

        if (modelClientConfig.getApiKey() == null || modelClientConfig.getApiKey().isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config api_key is required for " + clientName + ".");
        }
        if (modelClientConfig.getApiBase() == null || modelClientConfig.getApiBase().isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config api_base is required for " + clientName + ".");
        }
    }
    protected HttpClient buildHttpClient(double timeoutSeconds) {
        HttpClient.Builder builder = HttpClient.newBuilder()
                .version(HttpClient.Version.HTTP_1_1)
                .connectTimeout(Duration.ofMillis(Math.max(1_000L, BigDecimal.valueOf(timeoutSeconds).multiply(BigDecimal.valueOf(1_000)).setScale(0, RoundingMode.HALF_UP).longValue())));
        SslUtils.configureHttpClientSsl(
                builder,
                modelClientConfig.getApiBase(),
                modelClientConfig.isVerifySsl(),
                modelClientConfig.getSslCert());
        return builder.build();
    }
    protected void applyConfiguredHeaders(HttpRequest.Builder builder, boolean includeJsonContentType) {
        if (includeJsonContentType) {
            builder.setHeader("Content-Type", "application/json");
        }
        if (modelClientConfig.getApiKey() != null && !modelClientConfig.getApiKey().isBlank()) {
            builder.setHeader("Authorization", "Bearer " + modelClientConfig.getApiKey());
        }
        for (Map.Entry<String, String> entry : modelClientConfig.getHeaders().entrySet()) {
            if (entry.getKey() == null || entry.getKey().isBlank() || entry.getValue() == null) {
                continue;
            }
            builder.setHeader(entry.getKey(), entry.getValue());
        }
    }

    // ==================== Message / Tool Conversion ====================

    /**
     * 把消息对象转换为 OpenAI 风格的角色/内容字典列表。
     *
     * @param messages 字符串、消息对象列表或已转换好的字典列表
     * @return 字典列表
     */
    @SuppressWarnings("unchecked")
    protected List<Map<String, Object>> convertMessagesToDict(Object messages) {
        if (messages == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "The message sent to the llm cannot be empty.");
        }
        if (messages instanceof String s) {
            return List.of(Map.of("role", "user", "content", s));
        }
        if (!(messages instanceof List<?> list)) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Unsupported message type: " + messages.getClass());
        }
        if (list.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "The message sent to the llm cannot be empty.");
        }
        if (list.get(0) instanceof Map) {
            return (List<Map<String, Object>>) messages;
        }
        List<Map<String, Object>> result = new ArrayList<>();
        for (Object item : list) {
            result.add(toMessageDict(item));
        }
        return result;
    }

    /** 单条消息转 OpenAI dict：assistant 带 tool_calls，tool 带 tool_call_id。 */
    private static Map<String, Object> toMessageDict(Object item) {
        BaseMessage msg = item instanceof BaseMessage x ? x : null;
        Map<String, Object> dict = new LinkedHashMap<>();
        dict.put("role", msg.getRole());
        dict.put("content", msg.getContent());
        if (msg instanceof AssistantMessage am && am.getToolCalls() != null && !am.getToolCalls().isEmpty()) {
            List<Map<String, Object>> toolCalls = new ArrayList<>();
            for (var tc : am.getToolCalls()) {
                toolCalls.add(Map.of(
                        "id", tc.getId(),
                        "type", tc.getType(),
                        "function", Map.of(
                                "name", tc.getName(),
                                "arguments", tc.getArguments())));
            }
            dict.put("tool_calls", toolCalls);
        }
        if (msg instanceof ToolMessage tm) {
            dict.put("tool_call_id", tm.getToolCallId());
        }
        return dict;
    }


    /**
     * 把工具定义转换为 OpenAI 风格的结构。
     *
     * @param tools 工具列表
     * @return 转换结果；无工具时返回 null
     */
    @SuppressWarnings("unchecked")
    protected List<Map<String, Object>> convertToolsToDict(Object tools) {
        if (tools instanceof List<?> list && !list.isEmpty() && list.get(0) instanceof Map) {
            return (List<Map<String, Object>>) tools;
        }
        if (tools instanceof List<?> list && !list.isEmpty()) {
            return convertToolListToDict(list);
        }
        return new ArrayList<>();
    }

    /**
     * 把 {@link ToolInfo} 列表逐项转成 OpenAI function 描述。
     *
     * @param list 工具列表（首元素不是 Map）
     * @return OpenAI 格式的工具描述列表
     */
    private static List<Map<String, Object>> convertToolListToDict(List<?> list) {
        List<Map<String, Object>> result = new ArrayList<>();
        for (Object item : list) {
            ToolInfo tool = item instanceof ToolInfo x ? x : null;
            result.add(Map.of(
                    "type", tool.getType(),
                    "function", Map.of(
                            "name", tool.getName(),
                            "description", tool.getDescription() != null ? tool.getDescription() : "",
                            "parameters", tool.getParameters() != null ? tool.getParameters() : Map.of()
                    )
            ));
        }
        return result;
    }

    /**
     * 组装请求参数的入参。
     *
     * @param messages    消息
     * @param tools       工具定义
     * @param temperature 采样温度
     * @param topP        核采样阈值
     * @param model       模型名
     * @param stop        停止词
     * @param maxTokens   最大生成 token 数
     * @param stream      是否流式
     * @param extraKwargs 透传参数
     */
    public record RequestSpec(Object messages, Object tools, Double temperature, Double topP,
            String model, String stop, Integer maxTokens, boolean stream,
            Map<String, Object> extraKwargs) {
    }

    protected Map<String, Object> buildRequestParams(RequestSpec spec) {
        Object messages = spec.messages();
        Object tools = spec.tools();
        Double temperature = spec.temperature();
        Double topP = spec.topP();
        String model = spec.model();
        String stop = spec.stop();
        Integer maxTokens = spec.maxTokens();
        boolean stream = spec.stream();
        Map<String, Object> extraKwargs = spec.extraKwargs();
        String resolvedModel = null;
        if (model != null) {
            resolvedModel = model;
        } else if (modelConfig != null) {
            resolvedModel = modelConfig.getModelName();
        }
        if (resolvedModel == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CONFIG_ERROR,
                    "error_msg", "The model cannot be None.");
        }

        List<Map<String, Object>> messagesDict = convertMessagesToDict(messages);

        Map<String, Object> params = new LinkedHashMap<>();
        params.put("model", resolvedModel);
        params.put("messages", messagesDict);
        params.put("stream", stream);

        Sampling sampling = applySamplingParams(params, temperature, topP, stop, maxTokens);

        List<Map<String, Object>> toolsDict = convertToolsToDict(tools);
        if (toolsDict != null && !toolsDict.isEmpty()) {
            params.put("tools", toolsDict);
            params.put("tool_choice", "auto");
        }

        logRequestParams(resolvedModel, messagesDict, toolsDict, sampling, stream);
        applyExtraParams(params, extraKwargs);
        return params;
    }

    /** 一次请求的采样相关取值，仅供日志复用。 */
    private record Sampling(double temperature, double topP, Integer maxTokens) {
    }

    /** 把采样默认值写进 params，并返回日志要用的那几个值。 */
    private Sampling applySamplingParams(Map<String, Object> params, Double temperature, Double topP,
            String stop, Integer maxTokens) {
        double finalTemp = resolveTemperature(temperature);
        params.put("temperature", finalTemp);

        double finalTopP = resolveTopP(topP);
        params.put("top_p", finalTopP);

        Integer finalMaxTokens = resolveMaxTokens(maxTokens);
        if (finalMaxTokens != null) {
            params.put("max_tokens", finalMaxTokens);
        }

        applyIdentityParams(params);

        String finalStop = resolveStop(stop);
        if (finalStop != null) {
            params.put("stop", finalStop);
        }
        return new Sampling(finalTemp, finalTopP, finalMaxTokens);
    }

    /**
     * 采样温度：显式入参优先，其次配置，最后内置默认 0.95。
     *
     * @param temperature 调用方显式温度，可为 null
     * @return 实际下发的温度
     */
    private double resolveTemperature(Double temperature) {
        if (temperature != null) {
            return temperature;
        }
        if (modelConfig != null && modelConfig.getTemperature() != null) {
            return modelConfig.getTemperature();
        }
        return 0.95;
    }

    /**
     * top_p：显式入参优先，其次配置，最后内置默认 0.1。
     *
     * @param topP 调用方显式 top_p，可为 null
     * @return 实际下发的 top_p
     */
    private double resolveTopP(Double topP) {
        if (topP != null) {
            return topP;
        }
        if (modelConfig != null && modelConfig.getTopP() != null) {
            return modelConfig.getTopP();
        }
        return 0.1;
    }

    /**
     * max_tokens：显式入参优先，其次配置；都没有时返回 null（不下发该参数）。
     *
     * @param maxTokens 调用方显式 max_tokens，可为 null
     * @return 实际下发的 max_tokens，可能为 null
     */
    private Integer resolveMaxTokens(Integer maxTokens) {
        if (maxTokens != null) {
            return maxTokens;
        }
        return modelConfig != null ? modelConfig.getMaxTokens() : null;
    }

    /**
     * stop：显式入参优先，其次配置；都没有时返回 null。
     *
     * @param stop 调用方显式 stop，可为 null
     * @return 实际下发的 stop，可能为 null
     */
    private String resolveStop(String stop) {
        if (stop != null) {
            return stop;
        }
        return modelConfig != null ? modelConfig.getStop() : null;
    }

    /**
     * user / seed 只在配置里显式给出时才下发。
     *
     * @param params 待填充的请求参数
     */
    private void applyIdentityParams(Map<String, Object> params) {
        if (modelConfig == null) {
            return;
        }
        if (modelConfig.getUser() != null) {
            params.put("user", modelConfig.getUser());
        }
        if (modelConfig.getSeed() != null) {
            params.put("seed", modelConfig.getSeed());
        }
    }

    /** 打点：请求参数落日志（Python 对齐口径）。 */
    private void logRequestParams(String resolvedModel, List<Map<String, Object>> messagesDict,
            List<Map<String, Object>> toolsDict, Sampling sampling, boolean stream) {
        String toolsJson = null;
        String messagesJson = null;
        try {
            if (toolsDict != null) {
                toolsJson = JSON_MAPPER.writeValueAsString(toolsDict);
            }
            messagesJson = JSON_MAPPER.writeValueAsString(messagesDict);
        } catch (JsonProcessingException ignored) {
            toolsJson = String.valueOf(toolsDict);
            messagesJson = String.valueOf(messagesDict);
        }
        String clientName = modelClientConfig != null ? modelClientConfig.getClientProvider() : "unknown";
        com.openjiuwen.core.common.logging.Loggers.LLM.info(
                "Before request chat model, LLM request params ready. " +
                "model_name={}, model_provider={}, messages={}, tools={}, " +
                "temperature={}, top_p={}, max_tokens={}, is_stream={}",
                new Object[]{resolvedModel, clientName, messagesJson, toolsJson,
                        sampling.temperature(), sampling.topP(), sampling.maxTokens(), stream}
        );
    }

    /** 合并 modelConfig.extraFields 与调用方 extraKwargs（过滤内部参数）。 */
    private void applyExtraParams(Map<String, Object> params, Map<String, Object> extraKwargs) {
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
    }


    // ==================== Abstract Methods ====================

    /**
     * 同步调用模型。
     *
     * @param spec 调用参数
     * @return 完整回复
     * @throws Exception 调用失败
     */
    public abstract AssistantMessage invoke(com.openjiuwen.core.foundation.llm.Model.CallSpec spec)
            throws Exception;

    /**
     * 流式调用模型。
     *
     * @param spec 调用参数
     * @return 增量回复迭代器
     * @throws Exception 调用失败
     */
    public abstract Iterator<AssistantMessageChunk> stream(com.openjiuwen.core.foundation.llm.Model.CallSpec spec)
            throws Exception;

    /**
     * 根据文本生成图片。
     *
     * @param spec 生成参数
     * @return 图片生成结果
     * @throws Exception 生成失败
     */
    public abstract ImageGenerationResponse generateImage(
            com.openjiuwen.core.foundation.llm.Model.ImageGenSpec spec) throws Exception;

    /**
     * 根据文本合成语音。
     *
     * @param messages 待合成文本
     * @param model    模型名
     * @param voice    音色
     * @param languageType 语言类型
     * @param kwargs   透传参数
     * @return 语音生成结果
     * @throws Exception 生成失败
     */
    public abstract AudioGenerationResponse generateSpeech(List<UserMessage> messages,
                                                           String model,
                                                           String voice,
                                                           String languageType,
                                                           Map<String, Object> kwargs) throws Exception;

    /**
     * 根据文本与参考素材生成视频。
     *
     * @param spec 生成参数
     * @return 视频生成结果
     * @throws Exception 生成失败
     */
    public abstract VideoGenerationResponse generateVideo(
            com.openjiuwen.core.foundation.llm.Model.VideoGenSpec spec) throws Exception;
}
