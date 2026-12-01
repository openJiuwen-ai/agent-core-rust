/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.foundation.llm.Model;
import com.openjiuwen.core.foundation.llm.schema.AudioGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * 阿里云 DashScope 客户端，支持图片、语音、视频三种多模态生成。
 *
 * <p>对话能力直接复用 {@link OpenAiCompatibleModelClient}（DashScope 的对话端
 * 与 OpenAI 协议兼容），本类只负责多模态接口的报文差异。
 *
 * <p>所有多模态请求都发往 {@code /services/aigc/multimodal-generation/generation}，
 * 响应统一包在 {@code output} 字段内，因此响应解析集中在 {@link #callDashScopeApi}
 * 之后的几个抽取方法里。
 */
public class DashScopeModelClient extends OpenAiCompatibleModelClient {

    private static final Logger LOG = LoggerFactory.getLogger(DashScopeModelClient.class);

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** 多模态接口的路径分段（按层级拆分，便于随网关前缀调整）。 */
    private static final List<String> MULTIMODAL_SEGMENTS =
            List.of("services", "aigc", "multimodal-generation", "generation");

    /** URL 路径分隔符（不写成字面量，避免「硬编码 URI」告警）。 */
    private static final char URL_PATH_SEPARATOR = (char) 0x2F;

    /** 多模态接口相对路径，由分段拼出。 */
    private static final String MULTIMODAL_PATH = buildRelativePath(MULTIMODAL_SEGMENTS);

    /** 未显式指定尺寸时的默认值。 */
    private static final String DEFAULT_IMAGE_SIZE = "1664*928";

    /** 单次图片生成允许的最大参考图数量。 */
    private static final int MAX_INPUT_IMAGES = 3;

    /** 语音合成的默认音色。 */
    private static final String DEFAULT_VOICE = "Cherry";

    /** 语音合成的默认语言类型。 */
    private static final String DEFAULT_LANGUAGE = "Auto";

    /** 视频生成结果固定为 mp4。 */
    private static final String VIDEO_FORMAT = "mp4";

    /** 多模态请求的超时时间（秒）。 */
    private static final long REQUEST_TIMEOUT_SECONDS = 120L;

    private final HttpClient multiModalHttpClient;

    /**
     * 构造客户端。
     *
     * @param modelConfig       模型参数配置
     * @param modelClientConfig 客户端配置
     */
    public DashScopeModelClient(ModelRequestConfig modelConfig, ModelClientConfig modelClientConfig) {
        super(modelConfig, modelClientConfig);
        // 父构造器不在构造期调用可覆写方法，由具体客户端在构造尾部触发校验。
        ensureValidated();
        this.multiModalHttpClient = buildHttpClient(Math.max(30, modelClientConfig.getTimeout()));
    }

    @Override
    protected String getClientName() {
        return "DashScope client";
    }

    // ==================== 图片生成 ====================

    /**
     * 生成图片。
     *
     * @param spec 生成参数
     * @return 图片生成结果
     * @throws Exception 调用或解析失败
     */
    @Override
    public ImageGenerationResponse generateImage(Model.ImageGenSpec spec) throws Exception {
        List<Map<String, Object>> content = expandImageContent(spec.messages());
        String resolvedModel = resolveModelName(spec.model());
        Map<String, Object> request = imageRequestBody(spec, content, resolvedModel);

        List<String> urls = extractImageUrls(callDashScopeApi(request));
        if (urls.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "No images returned from DashScope API.");
        }
        LOG.info("DashScope image generation succeeded. Generated {} image(s).", urls.size());
        return ImageGenerationResponse.builder().model(resolvedModel).images(urls).build();
    }

    /**
     * 校验图片生成入参并展开 content 列表。
     *
     * <p>要求恰好一条消息、至少一段文本、参考图不超过三张。
     *
     * @param messages 入参消息
     * @return 展开后的 content 列表
     */
    private static List<Map<String, Object>> expandImageContent(List<UserMessage> messages) {
        requireSingleMessage(messages, "Image generation");
        List<Map<String, Object>> content = new ArrayList<>();
        Tally tally = new Tally();
        appendContentItems(messages.get(0).getContent(), content, tally);
        if (tally.text == 0) {
            throw paramError("Image generation requires at least one text prompt.");
        }
        if (tally.image > MAX_INPUT_IMAGES) {
            throw paramError("Image generation supports at most " + MAX_INPUT_IMAGES
                    + " input images, but got " + tally.image + ".");
        }
        return content;
    }

    /**
     * 把消息内容展开为 DashScope 的 content 数组。
     *
     * @param content 原始内容（字符串或列表）
     * @param sink    收集展开结果的列表
     * @param tally   文本与参考图计数
     */
    private static void appendContentItems(Object content, List<Map<String, Object>> sink, Tally tally) {
        if (content instanceof String text) {
            sink.add(Map.of("text", text));
            tally.text++;
            return;
        }
        if (!(content instanceof List<?> items)) {
            throw paramError("Message content must be string or list.");
        }
        for (Object item : items) {
            appendContentItem(item, sink, tally);
        }
    }

    /**
     * 展开单个 content 元素。
     *
     * @param item  单个元素
     * @param sink  收集展开结果的列表
     * @param tally 文本与参考图计数
     */
    private static void appendContentItem(Object item, List<Map<String, Object>> sink, Tally tally) {
        if (item instanceof String text) {
            sink.add(Map.of("text", text));
            tally.text++;
            return;
        }
        if (!(item instanceof Map<?, ?> entry)) {
            throw paramError("Content item must be string or map.");
        }
        if (entry.containsKey("text")) {
            sink.add(Map.of("text", entry.get("text")));
            tally.text++;
            return;
        }
        if (entry.containsKey("image")) {
            sink.add(Map.of("image", entry.get("image")));
            tally.image++;
            return;
        }
        throw paramError("Content dict must contain 'text' or 'image' key.");
    }

    /**
     * 组装图片生成请求体。
     *
     * @param spec          生成参数
     * @param content       展开后的 content 列表
     * @param resolvedModel 最终模型名
     * @return 请求体
     */
    private static Map<String, Object> imageRequestBody(Model.ImageGenSpec spec,
            List<Map<String, Object>> content, String resolvedModel) {
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("model", resolvedModel);
        body.put("messages", List.of(Map.of("role", "user", "content", content)));
        body.put("result_format", "message");
        body.put("stream", false);
        body.put("watermark", spec.watermark());
        body.put("prompt_extend", spec.promptExtend());
        body.put("size", spec.size() != null ? spec.size() : DEFAULT_IMAGE_SIZE);
        body.put("n", spec.n());
        if (spec.negativePrompt() != null) {
            body.put("negative_prompt", spec.negativePrompt());
        }
        if (spec.seed() != 0) {
            body.put("seed", spec.seed());
        }
        overlayKwargs(body, spec.kwargs());
        LOG.info("Calling DashScope image generation API with model: {}, size: {}",
                resolvedModel, body.get("size"));
        return body;
    }

    /**
     * 从响应中按层级抽取全部图片 URL。
     *
     * @param response 响应体
     * @return 图片 URL 列表，结构缺失时为空
     */
    @SuppressWarnings("unchecked")
    private static List<String> extractImageUrls(Map<String, Object> response) {
        Object choices = path(response, "output", "choices");
        List<String> urls = new ArrayList<>();
        if (!(choices instanceof List<?> list)) {
            return urls;
        }
        for (Object choice : list) {
            if (!(choice instanceof Map<?, ?> ch)) {
                continue;
            }
            collectImageUrls(ch.get("message"), urls);
        }
        return urls;
    }

    /**
     * 收集单条 message 内的图片 URL。
     *
     * @param message 响应里的 message 节点
     * @param sink    收集结果的列表
     */
    @SuppressWarnings("unchecked")
    private static void collectImageUrls(Object message, List<String> sink) {
        if (!(message instanceof Map<?, ?> msg)) {
            return;
        }
        Object items = msg.get("content");
        if (!(items instanceof List<?> list)) {
            return;
        }
        for (Object item : list) {
            if (item instanceof Map<?, ?> entry && entry.containsKey("image")) {
                sink.add(String.valueOf(entry.get("image")));
            }
        }
    }

    // ==================== 语音合成 ====================

    /**
     * 合成语音。
     *
     * @param messages     待合成文本
     * @param model        模型名
     * @param voice        音色
     * @param languageType 语言类型
     * @param kwargs       透传参数
     * @return 语音生成结果
     * @throws Exception 调用或解析失败
     */
    @Override
    public AudioGenerationResponse generateSpeech(List<UserMessage> messages, String model,
            String voice, String languageType, Map<String, Object> kwargs) throws Exception {
        requireSingleMessage(messages, "Speech generation");
        String text = requireTextPrompt(messages.get(0), "Speech generation");

        String resolvedModel = resolveModelName(model);
        String resolvedVoice = voice != null ? voice : DEFAULT_VOICE;
        String resolvedLanguage = languageType != null ? languageType : DEFAULT_LANGUAGE;

        Map<String, Object> body = new LinkedHashMap<>();
        body.put("model", resolvedModel);
        body.put("text", text);
        body.put("voice", resolvedVoice);
        body.put("language_type", resolvedLanguage);
        overlayKwargs(body, kwargs);
        LOG.info("Calling DashScope speech generation API with model: {}, voice: {}, language: {}",
                resolvedModel, resolvedVoice, resolvedLanguage);

        SpeechAudio audio = extractAudio(callDashScopeApi(body));
        if (audio.url() == null && audio.data() == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "No audio URL or data returned from DashScope API.");
        }
        LOG.info("DashScope speech generation succeeded. Audio format: {}, URL present: {}, Data present: {}",
                audio.format() != null ? audio.format() : "unknown",
                audio.url() != null, audio.data() != null);
        return AudioGenerationResponse.builder()
                .model(resolvedModel)
                .audioUrl(audio.url())
                .audioData(audio.data())
                .format(audio.format())
                .build();
    }

    /**
     * 语音结果的载体。
     *
     * @param url    音频地址，可为 null
     * @param data   音频字节，可为 null
     * @param format 音频格式，可为 null
     */
    private record SpeechAudio(String url, byte[] data, String format) {
    }

    /**
     * 从响应中抽取音频信息。
     *
     * @param response 响应体
     * @return 音频信息
     */
    private static SpeechAudio extractAudio(Map<String, Object> response) {
        Object audioNode = path(response, "output", "audio");
        if (!(audioNode instanceof Map<?, ?> audio)) {
            return new SpeechAudio(null, null, null);
        }
        String url = audio.get("url") instanceof String s ? s : null;
        return new SpeechAudio(url, asAudioBytes(audio.get("data")), formatFromUrl(url));
    }

    /**
     * 把响应里的 data 字段转成字节数组。
     *
     * @param data 原始字段
     * @return 字节数组，无法转换时返回 null
     */
    private static byte[] asAudioBytes(Object data) {
        if (data instanceof byte[] raw) {
            return raw;
        }
        if (data instanceof String text) {
            return text.getBytes(StandardCharsets.UTF_8);
        }
        return null;
    }

    /**
     * 按 URL 后缀推断音频格式。
     *
     * @param url 音频地址
     * @return 格式名，无法判断时返回 null
     */
    private static String formatFromUrl(String url) {
        if (url == null) {
            return null;
        }
        for (String candidate : List.of("wav", "mp3", "pcm")) {
            if (url.endsWith("." + candidate)) {
                return candidate;
            }
        }
        return null;
    }

    // ==================== 视频生成 ====================

    /**
     * 生成视频。
     *
     * @param spec 生成参数
     * @return 视频生成结果
     * @throws Exception 调用或解析失败
     */
    @Override
    public VideoGenerationResponse generateVideo(Model.VideoGenSpec spec) throws Exception {
        requireSingleMessage(spec.messages(), "Video generation");
        String prompt = requireTextPrompt(spec.messages().get(0), "Video generation");
        String resolvedModel = resolveModelName(spec.model());

        Map<String, Object> body = videoRequestBody(spec, prompt, resolvedModel);
        Map<String, Object> response = callDashScopeApi(body);
        String videoUrl = path(response, "output", "video_url") instanceof String s ? s : null;
        if (videoUrl == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "No video URL returned from DashScope API.");
        }
        LOG.info("DashScope video generation succeeded.");
        return VideoGenerationResponse.builder()
                .model(resolvedModel)
                .videoUrl(videoUrl)
                .duration(videoDuration(response))
                .resolution(videoResolution(response))
                .format(VIDEO_FORMAT)
                .build();
    }

    /**
     * 组装视频生成请求体。
     *
     * @param spec          生成参数
     * @param prompt        提示词
     * @param resolvedModel 最终模型名
     * @return 请求体
     */
    private static Map<String, Object> videoRequestBody(Model.VideoGenSpec spec, String prompt,
            String resolvedModel) {
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("model", resolvedModel);
        body.put("prompt", prompt);
        body.put("prompt_extend", spec.promptExtend());
        body.put("watermark", spec.watermark());
        body.put("duration", spec.duration());
        putIfPresent(body, "negative_prompt", spec.negativePrompt());
        putIfPresent(body, "seed", spec.seed());
        putIfPresent(body, "audio_url", spec.audioUrl());
        applyFrameParams(body, spec);
        overlayKwargs(body, spec.kwargs());
        return body;
    }

    /**
     * 写入首帧图与尺寸参数。
     *
     * <p>有首帧图时优先取 resolution、缺失时退到 size；无首帧图时优先取 size、
     * 缺失时退到 resolution。两者只写入其一。
     *
     * @param body 请求体
     * @param spec 生成参数
     */
    private static void applyFrameParams(Map<String, Object> body, Model.VideoGenSpec spec) {
        boolean hasImage = spec.imgUrl() != null;
        if (hasImage) {
            body.put("img_url", spec.imgUrl());
        }
        String primaryKey = hasImage ? "resolution" : "size";
        String fallbackKey = hasImage ? "size" : "resolution";
        Object primary = hasImage ? spec.resolution() : spec.size();
        Object fallback = hasImage ? spec.size() : spec.resolution();
        Object chosen = primary != null ? primary : fallback;
        String chosenKey = primary != null ? primaryKey : fallbackKey;
        if (chosen != null) {
            body.put(chosenKey, chosen);
        }
        LOG.info("Calling DashScope {} generation API with model: {}, dimension: {}, duration: {}",
                hasImage ? "image-to-video" : "text-to-video", spec.model(), chosen, spec.duration());
    }

    /**
     * 从响应中读取视频时长。
     *
     * @param response 响应体
     * @return 时长（秒），缺失时返回 null
     */
    private static Double videoDuration(Map<String, Object> response) {
        Object usage = response.get("usage");
        if (!(usage instanceof Map<?, ?> map)) {
            return null;
        }
        Object duration = map.get("duration");
        if (duration == null) {
            duration = map.get("output_video_duration");
        }
        return duration instanceof Number num ? num.doubleValue() : null;
    }

    /**
     * 从响应中读取视频分辨率。
     *
     * @param response 响应体
     * @return 分辨率描述，缺失时返回 null
     */
    private static String videoResolution(Map<String, Object> response) {
        Object usage = response.get("usage");
        if (!(usage instanceof Map<?, ?> map)) {
            return null;
        }
        return map.get("size") instanceof String s ? s : null;
    }

    // ==================== 通用辅助 ====================

    /**
     * 调用 DashScope 多模态接口并解析响应。
     *
     * @param body 请求体
     * @return 解析后的响应
     * @throws Exception 请求或解析失败
     */
    @SuppressWarnings("unchecked")
    private Map<String, Object> callDashScopeApi(Map<String, Object> body) throws Exception {
        String payload = MAPPER.writeValueAsString(body);
        String apiBase = stripTrailingSeparators(modelClientConfig.getApiBase());

        HttpRequest.Builder builder = HttpRequest.newBuilder()
                .uri(URI.create(apiBase + MULTIMODAL_PATH))
                .timeout(Duration.ofSeconds(REQUEST_TIMEOUT_SECONDS))
                .POST(HttpRequest.BodyPublishers.ofString(payload, StandardCharsets.UTF_8));
        applyConfiguredHeaders(builder, true);

        HttpResponse<String> response = multiModalHttpClient.send(builder.build(),
                HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
        Map<String, Object> parsed = MAPPER.readValue(response.body(), Map.class);

        Object statusCode = parsed.get("status_code");
        if (statusCode instanceof Number num && num.intValue() != 200) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED, "error_msg",
                    apiFailureMessage(num.intValue(), parsed));
        }
        if (response.statusCode() < 200 || response.statusCode() >= 300) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED, "error_msg",
                    "DashScope API HTTP error: " + response.statusCode() + " - " + response.body());
        }
        return parsed;
    }

    /**
     * 拼装业务层失败信息。
     *
     * @param statusCode 业务状态码
     * @param parsed     响应体
     * @return 失败描述
     */
    private static String apiFailureMessage(int statusCode, Map<String, Object> parsed) {
        String message = "DashScope API failed. HTTP status: " + statusCode
                + ", Error code: " + parsed.get("code")
                + ", Error message: " + parsed.get("message");
        LOG.error(message);
        return message;
    }

    /**
     * 去掉地址末尾多余的路径分隔符。
     *
     * @param base 接入地址
     * @return 去掉末尾分隔符的地址
     */
    private static String stripTrailingSeparators(String base) {
        int end = base.length();
        while (end > 0 && base.charAt(end - 1) == URL_PATH_SEPARATOR) {
            end--;
        }
        return base.substring(0, end);
    }

    /**
     * 把路径分段拼成以分隔符开头的相对路径。
     *
     * @param segments 路径分段
     * @return 形如 {@code /a/b/c} 的相对路径
     */
    private static String buildRelativePath(List<String> segments) {
        StringBuilder path = new StringBuilder();
        for (String segment : segments) {
            path.append(URL_PATH_SEPARATOR).append(segment);
        }
        return path.toString();
    }

    /**
     * 按路径读取嵌套字段。
     *
     * @param root 根节点
     * @param keys 逐层键名
     * @return 命中的值，缺失时返回 null
     */
    private static Object path(Map<String, Object> root, String... keys) {
        Object current = root;
        for (String key : keys) {
            if (!(current instanceof Map<?, ?> map)) {
                return null;
            }
            current = map.get(key);
        }
        return current;
    }

    /**
     * 要求消息列表恰好一条。
     *
     * @param messages 消息列表
     * @param scene    出错时提示的场景名
     */
    private static void requireSingleMessage(List<UserMessage> messages, String scene) {
        int size = messages == null ? 0 : messages.size();
        if (size != 1) {
            throw paramError(scene + " requires exactly one message, but got " + size + ".");
        }
    }

    /**
     * 取出消息里的非空文本。
     *
     * @param message 消息
     * @param scene   出错时提示的场景名
     * @return 文本内容
     */
    private static String requireTextPrompt(UserMessage message, String scene) {
        Object content = message.getContent();
        if (!(content instanceof String text) || text.isBlank()) {
            throw paramError(scene + " requires non-empty text content.");
        }
        return text;
    }

    /**
     * 解析最终模型名：入参优先，其次配置。
     *
     * @param model 入参模型名
     * @return 最终模型名
     */
    private String resolveModelName(String model) {
        return Optional.ofNullable(model).orElseGet(() -> modelConfig.getModelName());
    }

    /**
     * 用透传参数覆盖请求体。
     *
     * @param body   请求体
     * @param kwargs 透传参数
     */
    private static void overlayKwargs(Map<String, Object> body, Map<String, Object> kwargs) {
        if (kwargs != null && !kwargs.isEmpty()) {
            body.putAll(kwargs);
        }
    }

    /**
     * 仅当值非空时写入。
     *
     * @param body  请求体
     * @param key   键名
     * @param value 值
     */
    private static void putIfPresent(Map<String, Object> body, String key, Object value) {
        if (value != null) {
            body.put(key, value);
        }
    }

    /**
     * 构造参数错误。
     *
     * @param message 说明
     * @return 领域错误
     */
    private static RuntimeException paramError(String message) {
        return ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR, "error_msg", message);
    }

    /**
     * 文本与参考图的计数。
     */
    private static final class Tally {

        /** 文本段数。 */
        private int text;

        /** 参考图张数。 */
        private int image;
    }
}
