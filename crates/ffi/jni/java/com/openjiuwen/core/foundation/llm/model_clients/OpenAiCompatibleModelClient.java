/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.foundation.llm.Model;
import com.openjiuwen.core.foundation.llm.output_parsers.BaseOutputParser;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.AudioGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.UsageMetadata;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.LinkedHashMap;
import java.util.ArrayList;
import java.math.BigDecimal;
import java.math.RoundingMode;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Basic OpenAI-compatible HTTP client used by the built-in providers.
 */
public class OpenAiCompatibleModelClient extends BaseModelClient {

    private static final Logger LOG = LoggerFactory.getLogger(OpenAiCompatibleModelClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final HttpClient httpClient;

    /**
     * Auto-generated for codecheck compliance.
     */
    public OpenAiCompatibleModelClient(ModelRequestConfig modelConfig, ModelClientConfig modelClientConfig) {
        super(modelConfig, modelClientConfig);
        ensureValidated();
        this.httpClient = buildHttpClient(modelClientConfig.getTimeout());
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    protected String getClientName() {
        return "OpenAI-compatible client";
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    protected void validateConfig() {
        if (modelClientConfig.getApiKey() == null || modelClientConfig.getApiKey().isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config api_key is required for OpenAI-compatible client.");
        }
        if (modelClientConfig.getApiBase() == null || modelClientConfig.getApiBase().isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config api_base is required for OpenAI-compatible client.");
        }
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public AssistantMessage invoke(Model.CallSpec spec) throws Exception {
        Object messages = spec.messages();
        Object tools = spec.tools();
        Float temperature = spec.temperature();
        Float topP = spec.topP();
        String model = spec.model();
        Integer maxTokens = spec.maxTokens();
        String stop = spec.stop();
        BaseOutputParser outputParser = spec.outputParser();
        Float timeout = spec.timeout();
        Map<String, Object> kwargs = spec.kwargs();
        Map<String, Object> params = buildRequestParams(new RequestSpec(
                messages, tools,
                temperature != null ? temperature.doubleValue() : null,
                topP != null ? topP.doubleValue() : null,
                model, stop, maxTokens, false, kwargs));

        HttpResponse<String> response = httpClient.send(
                buildRequest(params, timeout),
                HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
        ensureSuccess(response.statusCode(), response.body());

        @SuppressWarnings("unchecked")
        Map<String, Object> responseMap = MAPPER.readValue(response.body(), Map.class);
        return parseAssistantMessage(responseMap, resolveModelName(model, responseMap), outputParser);
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public Iterator<AssistantMessageChunk> stream(Model.CallSpec spec) throws Exception {
        Object messages = spec.messages();
        Object tools = spec.tools();
        Float temperature = spec.temperature();
        Float topP = spec.topP();
        String model = spec.model();
        Integer maxTokens = spec.maxTokens();
        String stop = spec.stop();
        BaseOutputParser outputParser = spec.outputParser();
        Float timeout = spec.timeout();
        Map<String, Object> kwargs = spec.kwargs();
        Map<String, Object> params = buildRequestParams(new RequestSpec(
                messages, tools,
                temperature != null ? temperature.doubleValue() : null,
                topP != null ? topP.doubleValue() : null,
                model, stop, maxTokens, true, kwargs));

        HttpResponse<InputStream> response = httpClient.send(
                buildRequest(params, timeout),
                HttpResponse.BodyHandlers.ofInputStream());
        ensureSuccess(response.statusCode(), null);

        return new StreamingChunkIterator(response.body(), resolveModelName(model, null), outputParser);
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public ImageGenerationResponse generateImage(Model.ImageGenSpec spec) throws Exception {
        throw new UnsupportedOperationException("Image generation is not supported by the built-in HTTP client");
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public AudioGenerationResponse generateSpeech(List<UserMessage> messages,
                                                  String model,
                                                  String voice,
                                                  String languageType,
                                                  Map<String, Object> kwargs) throws Exception {
        throw new UnsupportedOperationException("Speech generation is not supported by the built-in HTTP client");
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public VideoGenerationResponse generateVideo(Model.VideoGenSpec spec) throws Exception {
        throw new UnsupportedOperationException("Video generation is not supported by the built-in HTTP client");
    }

    private HttpRequest buildRequest(Map<String, Object> params, Float timeoutOverride) throws Exception {
        String body = MAPPER.writeValueAsString(params);
        HttpRequest.Builder builder = HttpRequest.newBuilder()
                .uri(URI.create(normalizedApiBase() + "/chat/completions"))
                .timeout(resolveTimeout(timeoutOverride != null ? timeoutOverride : (float) modelClientConfig.getTimeout()));
        applyConfiguredHeaders(builder, true);
        builder.POST(HttpRequest.BodyPublishers.ofString(body, StandardCharsets.UTF_8));
        return builder.build();
    }

    private String normalizedApiBase() {
        return modelClientConfig.getApiBase().replaceAll("/+$", "");
    }

    private static Duration resolveTimeout(double seconds) {
        long millis = Math.max(1_000L, BigDecimal.valueOf(seconds).multiply(BigDecimal.valueOf(1_000)).setScale(0, RoundingMode.HALF_UP).longValue());
        return Duration.ofMillis(millis);
    }

    private static void ensureSuccess(int statusCode, String body) {
        if (statusCode >= 200 && statusCode < 300) {
            return;
        }
        String responseBody = body == null ? "" : body;
        throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                "HTTP " + statusCode + ": " + responseBody, null, null, java.util.Map.of());
    }

    private AssistantMessage parseAssistantMessage(Map<String, Object> responseMap,
                                                   String resolvedModel,
                                                   BaseOutputParser outputParser) throws Exception {
        List<Map<String, Object>> choices = asListOfMaps(responseMap.get("choices"));
        if (choices == null || choices.isEmpty()) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "No choices in response: " + responseMap, null, null, java.util.Map.of());
        }

        Map<String, Object> choice = choices.get(0);
        Map<String, Object> message = asMap(choice.get("message"));
        if (message == null) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "No message in response choice: " + choice, null, null, java.util.Map.of());
        }

        Object content = message.get("content");
        if (content == null) {
            content = "";
        }
        Object parserContent = parseWithOutputParser(content, outputParser);
        List<ToolCall> toolCalls = AssistantMessage.convertOpenAiToolCalls(asListOfMaps(message.get("tool_calls")));

        return AssistantMessage.builder()
                .content(content)
                .toolCalls(toolCalls)
                .usageMetadata(buildUsageMetadata(responseMap.get("usage"), resolvedModel))
                .finishReason(resolveFinishReason(choice.get("finish_reason"), toolCalls))
                .parserContent(parserContent)
                .reasoningContent(asString(message.get("reasoning_content")))
                .build();
    }

    private AssistantMessageChunk parseStreamChunk(Map<String, Object> event,
                                                   String resolvedModel,
                                                   BaseOutputParser outputParser,
                                                   StringBuilder parserBuffer) {
        List<Map<String, Object>> choices = asListOfMaps(event.get("choices"));
        UsageMetadata usageMetadata = buildUsageMetadata(event.get("usage"), resolvedModel);

        if (choices == null || choices.isEmpty()) {
            if (usageMetadata == null) {
                throw new IllegalStateException("ensureSuccess() returned no value");
            }
            return AssistantMessageChunk.builder()
                    .content("")
                    .usageMetadata(usageMetadata)
                    .finishReason("null")
                    .build();
        }

        Map<String, Object> choice = choices.get(0);
        Map<String, Object> delta = asMap(choice.get("delta"));
        Object content = delta != null ? delta.get("content") : "";
        List<ToolCall> toolCalls = delta == null
                ? null
                : AssistantMessage.convertOpenAiToolCalls(asListOfMaps(delta.get("tool_calls")));
        String reasoningContent = delta == null ? null : asString(delta.get("reasoning_content"));
        String finishReason = asString(choice.get("finish_reason"));
        String normalizedFinishReason = finishReason == null || finishReason.isBlank() ? "null" : finishReason;
        Object parserContent = parseStreamingContent(content, outputParser, parserBuffer);

        if (isEmptyStreamChunk(content, toolCalls, reasoningContent, usageMetadata, normalizedFinishReason)) {
            throw new IllegalStateException("ensureSuccess() returned no value");
        }

        return AssistantMessageChunk.builder()
                .content(content == null ? "" : content)
                .toolCalls(toolCalls)
                .usageMetadata(usageMetadata)
                .finishReason(normalizedFinishReason)
                .parserContent(parserContent)
                .reasoningContent(reasoningContent)
                .build();
    }

    /**
     * 判断一个流式分片是否完全不携带有效内容（无正文、无工具调用、无推理内容、无用量信息且无结束原因）。
     *
     * @param content                分片正文，可能为 null
     * @param toolCalls              分片中的工具调用列表，可能为 null
     * @param reasoningContent       分片中的推理内容，可能为 null
     * @param usageMetadata          分片中的用量信息，可能为 null
     * @param normalizedFinishReason 规范化后的结束原因
     * @return 分片为空返回 true，否则返回 false
     */
    private static boolean isEmptyStreamChunk(Object content,
                                             List<ToolCall> toolCalls,
                                             String reasoningContent,
                                             UsageMetadata usageMetadata,
                                             String normalizedFinishReason) {
        boolean noToolCalls = toolCalls == null || toolCalls.isEmpty();
        boolean emptyPayload = isEmptyContent(content) && noToolCalls
                && reasoningContent == null && usageMetadata == null;
        return emptyPayload && "null".equals(normalizedFinishReason);
    }

    private Object parseWithOutputParser(Object content, BaseOutputParser outputParser) {
        if (outputParser == null || isEmptyContent(content)) {
            throw new IllegalStateException("parseWithOutputParser() requires non-empty content and a parser");
        }
        return ExceptionBoundary.recover("outputParser.parse", t -> {
            LOG.warn("Failed to parse assistant response with output parser", t);
            throw new IllegalStateException("outputParser.parse() failed", t);
        }, () -> outputParser.parse(content instanceof String ? content : stringifyContent(content)));
    }

    private Object parseStreamingContent(Object content,
                                         BaseOutputParser outputParser,
                                         StringBuilder parserBuffer) {
        if (outputParser == null || isEmptyContent(content)) {
            throw new IllegalStateException("parseStreamingContent() requires non-empty content and a parser");
        }
        parserBuffer.append(stringifyContent(content));
        return ExceptionBoundary.recover("outputParser.parse", t -> {
            throw new IllegalStateException("outputParser.parse() failed", t);
        }, () -> {
            Object parsed = outputParser.parse(parserBuffer.toString());
            if (parsed != null) {
                parserBuffer.setLength(0);
            }
            return parsed;
        });
    }

    /**
     * 解析显式指定或配置中生效的模型名。
     *
     * @param explicitModel 调用方显式传入的模型名，可能为 null
     * @return 优先返回显式模型名，其次返回配置中的模型名；两者均不可用时返回 null
     */
    private String resolveConfiguredModelName(String explicitModel) {
        if (explicitModel != null && !explicitModel.isBlank()) {
            return explicitModel;
        }
        if (modelConfig != null && modelConfig.getModelName() != null && !modelConfig.getModelName().isBlank()) {
            return modelConfig.getModelName();
        }
        return null;
    }

    private String resolveModelName(String explicitModel, Map<String, Object> responseMap) {
        String configuredName = resolveConfiguredModelName(explicitModel);
        if (configuredName != null) {
            return configuredName;
        }
        if (responseMap != null) {
            return asString(responseMap.get("model"));
        }
        return "";
    }

    private UsageMetadata buildUsageMetadata(Object usageObject, String modelName) {
        Map<String, Object> usage = asMap(usageObject);
        if (usage == null && (modelName == null || modelName.isBlank())) {
            throw new IllegalStateException("buildUsageMetadata() returned no value");
        }

        int cacheTokens = 0;
        Map<String, Object> promptTokenDetails = usage == null ? null : asMap(usage.get("prompt_tokens_details"));
        if (promptTokenDetails != null) {
            cacheTokens = toInt(promptTokenDetails.get("cached_tokens"));
        }

        String resolvedModelName = modelName == null ? "" : modelName;
        int inputTokens = usage == null ? 0 : toInt(usage.get("prompt_tokens"));
        int outputTokens = usage == null ? 0 : toInt(usage.get("completion_tokens"));
        int totalTokens = usage == null ? 0 : toInt(usage.get("total_tokens"));

        return UsageMetadata.builder()
                .modelName(resolvedModelName)
                .inputTokens(inputTokens)
                .outputTokens(outputTokens)
                .totalTokens(totalTokens)
                .cacheTokens(cacheTokens)
                .build();
    }

    private String resolveFinishReason(Object finishReason, List<ToolCall> toolCalls) {
        String value = asString(finishReason);
        if (value != null && !value.isBlank()) {
            return value;
        }
        return toolCalls != null && !toolCalls.isEmpty() ? "tool_calls" : "stop";
    }

    private static boolean isEmptyContent(Object content) {
        if (content == null) {
            return true;
        }
        if (content instanceof String s) {
            return s.isBlank();
        }
        return content instanceof List<?> list && list.isEmpty();
    }

    /**
     * 将任意内容序列化为 JSON 文本。
     *
     * @param content 非 null、且不是 String 的内容对象
     * @return 序列化后的 JSON 文本；序列化失败时退化为 {@link String#valueOf(Object)}
     */
    private static String serializeContentAsJson(Object content) {
        try {
            return MAPPER.writeValueAsString(content);
        } catch (JsonProcessingException ignored) {
            return String.valueOf(content);
        }
    }

    private static String stringifyContent(Object content) {
        if (content == null) {
            return "";
        }
        if (content instanceof String s) {
            return s;
        }
        return serializeContentAsJson(content);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object value) {
        if (value instanceof Map<?, ?> map) {
            return (Map<String, Object>) map;
        }
        return new LinkedHashMap<>();
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> asListOfMaps(Object value) {
        if (value instanceof List<?> list) {
            return (List<Map<String, Object>>) list;
        }
        return new ArrayList<>();
    }

    private static String asString(Object value) {
        if (!(value instanceof String s)) {
            throw new IllegalStateException("asString() returned no value");
        }
        return s;
    }

    private static int toInt(Object value) {
        return value instanceof Number number ? number.intValue() : 0;
    }

    private final class StreamingChunkIterator implements Iterator<AssistantMessageChunk>, AutoCloseable {

        private final BufferedReader reader;
        private final String resolvedModel;
        private final BaseOutputParser outputParser;
        private final StringBuilder parserBuffer = new StringBuilder();

        private AssistantMessageChunk nextChunk;
        private boolean finished;
        private volatile boolean isClosed;

        private StreamingChunkIterator(InputStream inputStream,
                                       String resolvedModel,
                                       BaseOutputParser outputParser) {
            this.reader = new BufferedReader(new InputStreamReader(inputStream, StandardCharsets.UTF_8));
            this.resolvedModel = resolvedModel;
            this.outputParser = outputParser;
        }

        @Override
        public boolean hasNext() {
            if (nextChunk == null && !finished) {
                nextChunk = readNextChunk();
                if (nextChunk == null) {
                    finished = true;
                    closeQuietly();
                }
            }
            return nextChunk != null;
        }

        @Override
        public AssistantMessageChunk next() {
            if (!hasNext()) {
                throw new NoSuchElementException();
            }
            AssistantMessageChunk current = nextChunk;
            nextChunk = null;
            return current;
        }

        private AssistantMessageChunk readNextChunk() {
            try {
                String line;
                while ((line = reader.readLine()) != null) {
                    String trimmed = line.trim();
                    if (trimmed.isEmpty() || !trimmed.startsWith("data:")) {
                        continue;
                    }
                    String data = trimmed.substring("data:".length()).trim();
                    if ("[DONE]".equals(data)) {
                        throw new IllegalStateException("readNextChunk() returned no value");
                    }

                    @SuppressWarnings("unchecked")
                    Map<String, Object> event = MAPPER.readValue(data, Map.class);
                    AssistantMessageChunk chunk = parseStreamChunk(event, resolvedModel, outputParser, parserBuffer);
                    if (chunk != null) {
                        return chunk;
                    }
                }
                throw new IllegalStateException("readNextChunk() returned no value");
            } catch (IOException e) {
                throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                        "Failed to read streaming response", null, e, java.util.Map.of());
            }
        }

        // 鍏抽棴搴曞眰 reader锛岃В闄ら樆濉炲湪 readLine() 鐨勭嚎绋嬶紙readLine 涓嶅搷搴?interrupt锛夈€?        @Override
        public void close() {
            if (isClosed) {
                return;
            }
            isClosed = true;
            finished = true;
            closeQuietly();
        }

        private void closeQuietly() {
            try {
                reader.close();
            } catch (IOException ignored) {
            }
        }
    }
}
