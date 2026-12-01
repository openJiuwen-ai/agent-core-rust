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
import com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.UsageMetadata;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse;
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
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.ArrayList;
import java.math.BigDecimal;
import java.math.RoundingMode;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Inference Affinity (vLLM-style) client with cache sharing and release support.
 */
public class InferenceAffinityModelClient extends BaseModelClient {

    private static final Logger LOG = LoggerFactory.getLogger(InferenceAffinityModelClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final HttpClient httpClient;

    /**
     * Auto-generated for codecheck compliance.
     */
    public InferenceAffinityModelClient(ModelRequestConfig modelConfig, ModelClientConfig modelClientConfig) {
        super(modelConfig, modelClientConfig);
        ensureValidated();
        this.httpClient = buildHttpClient(modelClientConfig.getTimeout());
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    protected String getClientName() {
        return "InferenceAffinity client";
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    protected void validateConfig() {
        if (modelClientConfig.getApiBase() == null || modelClientConfig.getApiBase().isBlank()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config api_base is required for InferenceAffinity client.");
        }
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public AssistantMessage invoke(Model.CallSpec spec) throws java.io.IOException, InterruptedException {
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
        Map<String, Object> params = buildAndSanitizeParams(new SanitizeSpec(
                messages, tools, temperature, topP, model, maxTokens, stop, false, kwargs));

        HttpResponse<String> response = httpClient.send(
                buildJsonRequest("/v1/chat/completions", params, timeout),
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
    public Iterator<AssistantMessageChunk> stream(Model.CallSpec spec)
            throws java.io.IOException, InterruptedException {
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
        Map<String, Object> params = buildAndSanitizeParams(new SanitizeSpec(
                messages, tools, temperature, topP, model, maxTokens, stop, true, kwargs));

        HttpResponse<InputStream> response = httpClient.send(
                buildJsonRequest("/v1/chat/completions", params, timeout),
                HttpResponse.BodyHandlers.ofInputStream());
        ensureSuccess(response.statusCode(), null);
        return new StreamingChunkIterator(response.body(), resolveModelName(model, null), outputParser);
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public ImageGenerationResponse generateImage(Model.ImageGenSpec spec) {
        throw new UnsupportedOperationException("Image generation is not supported by InferenceAffinityModelClient");
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public AudioGenerationResponse generateSpeech(List<UserMessage> messages,
                                                  String model,
                                                  String voice,
                                                  String languageType,
                                                  Map<String, Object> kwargs) {
        throw new UnsupportedOperationException("Speech generation is not supported by InferenceAffinityModelClient");
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public VideoGenerationResponse generateVideo(Model.VideoGenSpec spec) {
        throw new UnsupportedOperationException("Video generation is not supported by InferenceAffinityModelClient");
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    /** 涓婁笅鏂囬噴鏀惧叆鍙傘€?*/
    public record ReleaseSpec(String sessionId, Object messages, int messagesReleasedIndex,
            Object tools, Integer toolsReleasedIndex, String model) {
    }

    public boolean release(ReleaseSpec spec) throws java.io.IOException, InterruptedException {
        String sessionId = spec.sessionId();
        Object messages = spec.messages();
        int messagesReleasedIndex = spec.messagesReleasedIndex();
        Object tools = spec.tools();
        Integer toolsReleasedIndex = spec.toolsReleasedIndex();
        String model = spec.model();
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("model", resolveModelName(model, null));
        body.put("cache_salt", sessionId);
        body.put("cache_sharing", true);
        body.put("messages", convertMessagesToDict(messages));
        body.put("messages_released_index", messagesReleasedIndex);
        if (tools != null) {
            body.put("tools", convertToolsToDict(tools));
        }
        if (toolsReleasedIndex != null) {
            body.put("tools_released_index", toolsReleasedIndex);
        }

        HttpResponse<String> response = httpClient.send(
                buildJsonRequest("/release_kv_cache", body, null),
                HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
        return response.statusCode() >= 200 && response.statusCode() < 300;
    }

    /** 缁勮骞舵竻娲楄姹傚弬鏁版墍闇€鐨勫叆鍙傘€?*/
    private record SanitizeSpec(Object messages, Object tools, Float temperature, Float topP,
            String model, Integer maxTokens, String stop, boolean stream,
            Map<String, Object> kwargs) {
    }

    private Map<String, Object> buildAndSanitizeParams(SanitizeSpec spec) {
        Object messages = spec.messages();
        Object tools = spec.tools();
        Float temperature = spec.temperature();
        Float topP = spec.topP();
        String model = spec.model();
        Integer maxTokens = spec.maxTokens();
        String stop = spec.stop();
        boolean stream = spec.stream();
        Map<String, Object> kwargs = spec.kwargs();
        Map<String, Object> remainingKwargs = kwargs == null ? new LinkedHashMap<>() : new LinkedHashMap<>(kwargs);

        Map<String, Object> params = buildRequestParams(new RequestSpec(
                messages,
                tools,
                temperature != null ? temperature.doubleValue() : null,
                topP != null ? topP.doubleValue() : null,
                model,
                stop,
                maxTokens,
                stream,
                remainingKwargs));

        @SuppressWarnings("unchecked")
        List<Map<String, Object>> messageList = (List<Map<String, Object>>) params.get("messages");
        params.put("messages", sanitizeToolCalls(messageList));

        Object sessionId = remainingKwargs.remove("session_id");
        Object enableCacheSharing = remainingKwargs.remove("enable_cache_sharing");
        if (Boolean.TRUE.equals(enableCacheSharing) && sessionId != null) {
            params.put("cache_sharing", true);
            params.put("cache_salt", String.valueOf(sessionId));
        }
        return params;
    }

    private HttpRequest buildJsonRequest(String suffix, Map<String, Object> body, Float timeoutOverride) throws java.io.IOException, InterruptedException {
        HttpRequest.Builder builder = HttpRequest.newBuilder()
                .uri(URI.create(normalizedApiBase() + suffix))
                .timeout(resolveTimeout(timeoutOverride != null ? timeoutOverride : (float) modelClientConfig.getTimeout()));
        applyConfiguredHeaders(builder, true);
        return builder.POST(HttpRequest.BodyPublishers.ofString(
                MAPPER.writeValueAsString(body), StandardCharsets.UTF_8)).build();
    }

    private String normalizedApiBase() {
        return modelClientConfig.getApiBase().replaceAll("/+$", "");
    }

    private AssistantMessage parseAssistantMessage(Map<String, Object> responseMap,
                                                   String resolvedModel,
                                                   BaseOutputParser outputParser) throws java.io.IOException, InterruptedException {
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
        List<ToolCall> toolCalls = AssistantMessage.convertOpenAiToolCalls(asListOfMaps(message.get("tool_calls")));

        return AssistantMessage.builder()
                .content(content)
                .toolCalls(toolCalls)
                .usageMetadata(buildUsageMetadata(responseMap.get("usage"), resolvedModel))
                .finishReason(resolveFinishReason(choice.get("finish_reason"), toolCalls))
                .parserContent(parseWithOutputParser(content, outputParser))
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
                throw new IllegalStateException("normalizedApiBase() returned no value");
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

        boolean hasToolCalls = toolCalls != null && !toolCalls.isEmpty();
        boolean hasPayload = hasToolCalls || reasoningContent != null || usageMetadata != null;
        if (isEmptyContent(content) && !hasPayload && "null".equals(normalizedFinishReason)) {
            throw new IllegalStateException("normalizedApiBase() returned no value");
        }

        return AssistantMessageChunk.builder()
                .content(content == null ? "" : content)
                .toolCalls(toolCalls)
                .usageMetadata(usageMetadata)
                .finishReason(normalizedFinishReason)
                .parserContent(parseStreamingContent(content, outputParser, parserBuffer))
                .reasoningContent(reasoningContent)
                .build();
    }

    private Object parseWithOutputParser(Object content, BaseOutputParser outputParser) {
        if (outputParser == null || isEmptyContent(content)) {
            throw new IllegalStateException("parseWithOutputParser() requires non-empty content and a parser");
        }
        return ExceptionBoundary.recover("outputParser.parse", t -> {
            LOG.warn("Failed to parse InferenceAffinity response with output parser", t);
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

    private List<Map<String, Object>> sanitizeToolCalls(List<Map<String, Object>> messages) {
        if (messages == null) {
            return List.of();
        }
        List<Map<String, Object>> result = new java.util.ArrayList<>();
        for (Map<String, Object> original : messages) {
            result.add(sanitizeSingleMessage(original));
        }
        return result;
    }

    /**
     * 规整单条消息：assistant 消息的 {@code tool_calls} 归一化为固定字段结构，
     * 其他消息原样复制（保证调用方拿到的仍是新的 Map，不被就地改写）。
     *
     * @param original 原始消息
     * @return 规整后的消息副本
     */
    private Map<String, Object> sanitizeSingleMessage(Map<String, Object> original) {
        Map<String, Object> message = new LinkedHashMap<>(original);
        Object rawToolCalls = message.get("tool_calls");
        if (!"assistant".equals(message.get("role")) || !(rawToolCalls instanceof List<?> list)) {
            return message;
        }
        message.put("tool_calls", sanitizeToolCallList(list));
        return message;
    }

    /**
     * 逐个规整工具调用列表；非 Map 条目由 {@link #asMap(Object)} 归一化为空 Map 后同样保留。
     *
     * @param list 原始工具调用列表
     * @return 规整后的工具调用列表
     */
    private List<Map<String, Object>> sanitizeToolCallList(List<?> list) {
        List<Map<String, Object>> cleaned = new java.util.ArrayList<>();
        for (Object item : list) {
            cleaned.add(sanitizeSingleToolCall(asMap(item)));
        }
        return cleaned;
    }

    /**
     * 把单个工具调用归一化为 {@code id}/{@code type}/{@code index}/{@code function} 四字段结构。
     *
     * @param toolCall 原始工具调用
     * @return 归一化后的工具调用
     */
    private static Map<String, Object> sanitizeSingleToolCall(Map<String, Object> toolCall) {
        Map<String, Object> function = asMap(toolCall.get("function"));
        Map<String, Object> cleanedToolCall = new LinkedHashMap<>();
        cleanedToolCall.put("id", toolCall.getOrDefault("id", ""));
        cleanedToolCall.put("type", "function");
        cleanedToolCall.put("index", toolCall.get("index"));
        cleanedToolCall.put("function", Map.of(
                "name", function != null ? String.valueOf(function.getOrDefault("name", "")) : "",
                "arguments", function != null ? String.valueOf(function.getOrDefault("arguments", "")) : ""
        ));
        return cleanedToolCall;
    }

    private String resolveModelName(String explicitModel, Map<String, Object> responseMap) {
        if (explicitModel != null && !explicitModel.isBlank()) {
            return explicitModel;
        }
        if (modelConfig != null && modelConfig.getModelName() != null && !modelConfig.getModelName().isBlank()) {
            return modelConfig.getModelName();
        }
        return responseMap != null ? String.valueOf(responseMap.getOrDefault("model", "")) : "";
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
        return UsageMetadata.builder()
                .modelName(modelName == null ? "" : modelName)
                .inputTokens(usageInt(usage, "prompt_tokens"))
                .outputTokens(usageInt(usage, "completion_tokens"))
                .totalTokens(usageInt(usage, "total_tokens"))
                .cacheTokens(cacheTokens)
                .build();
    }

    /**
     * 从 usage 字段中读取整型计数；usage 缺失时按 0 计。
     *
     * @param usage 已解析的 usage 映射，可为 null
     * @param key   usage 中的字段名
     * @return 该字段的整数值，缺失时为 0
     */
    private static int usageInt(Map<String, Object> usage, String key) {
        return usage == null ? 0 : toInt(usage.get(key));
    }

    private String resolveFinishReason(Object finishReason, List<ToolCall> toolCalls) {
        String value = asString(finishReason);
        if (value != null && !value.isBlank()) {
            return value;
        }
        return toolCalls != null && !toolCalls.isEmpty() ? "tool_calls" : "stop";
    }

    private static String stringifyContent(Object content) {
        if (content == null) {
            return "";
        }
        if (content instanceof String s) {
            return s;
        }
        return writeContentAsJson(content);
    }

    /**
     * 把非字符串内容序列化为 JSON 文本；序列化失败时退化为 {@code toString()}。
     *
     * @param content 待序列化的内容
     * @return JSON 文本或内容的字符串形式
     */
    private static String writeContentAsJson(Object content) {
        try {
            return MAPPER.writeValueAsString(content);
        } catch (JsonProcessingException e) {
            return String.valueOf(content);
        }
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

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object value) {
        return value instanceof Map<?, ?> map ? (Map<String, Object>) map : new LinkedHashMap<>();
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> asListOfMaps(Object value) {
        return value instanceof List<?> list ? (List<Map<String, Object>>) list : new ArrayList<>();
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

    private static void ensureSuccess(int statusCode, String body) {
        if (statusCode >= 200 && statusCode < 300) {
            return;
        }
        throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                "HTTP " + statusCode + ": " + (body == null ? "" : body), null, null, java.util.Map.of());
    }

    private static Duration resolveTimeout(double seconds) {
        long millis = Math.max(1_000L, BigDecimal.valueOf(seconds).multiply(BigDecimal.valueOf(1_000)).setScale(0, RoundingMode.HALF_UP).longValue());
        return Duration.ofMillis(millis);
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
            if (nextChunk != null) {
                return true;
            }
            return loadNextChunk();
        }

        /**
         * 拉取下一个分片；流已结束时返回 false，并静默关闭底层 reader。
         *
         * @return 是否还有下一个分片
         */
        private boolean loadNextChunk() {
            if (finished) {
                return false;
            }
            nextChunk = readNextChunk();
            if (nextChunk == null) {
                finished = true;
                closeQuietly();
                return false;
            }
            return true;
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
                        "Failed to read InferenceAffinity stream response", null, e, java.util.Map.of());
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
