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
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Alibaba Cloud DashScope Model Client.
 * <p>
 * Extends OpenAiCompatibleModelClient to support DashScope-specific multimodal
 * generation APIs (image, speech, video).
 * For chat completions, inherits all functionality from OpenAiCompatibleModelClient
 * since DashScope provides OpenAI-compatible chat API endpoints.
 */
public class DashScopeModelClient extends OpenAiCompatibleModelClient {

    private static final Logger LOG = LoggerFactory.getLogger(DashScopeModelClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final List<String> DASHSCOPE_VOICES = Arrays.asList(
            "Cherry", "Serena", "Ethan", "Chelsie", "Momo", "Vivian", "Moon", "Maia", "Kai", "Nofish",
            "Bella", "Jennifer", "Ryan", "Katerina", "Aiden", "Eldric Sage", "Mia", "Mochi", "Bellona",
            "Vincent", "Bunny", "Neil", "Elias", "Arthur", "Nini", "Ebona", "Seren", "Pip", "Stella",
            "Bodega", "Sonrisa", "Alek", "Dolce", "Sohee", "Ono Anna", "Lenn", "Emilien", "Andre",
            "Radio Gol", "Jada", "Dylan", "Li", "Marcus", "Roy", "Peter", "Sunny", "Eric", "Rocky", "Kiki"
    );

    private final HttpClient multiModalHttpClient;

    /**
     * Auto-generated for codecheck compliance.
     */
    public DashScopeModelClient(ModelRequestConfig modelConfig, ModelClientConfig modelClientConfig) {
        super(modelConfig, modelClientConfig);
        // 父构造器不再做校验（G.OBJ.02：构造期不调用可覆写方法），由各具体客户端在构造尾部触发。
        ensureValidated();
        this.multiModalHttpClient = buildHttpClient(Math.max(30, modelClientConfig.getTimeout()));
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    protected String getClientName() {
        return "DashScope client";
    }

    @Override
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public ImageGenerationResponse generateImage(Model.ImageGenSpec spec) throws Exception {
        List<UserMessage> messages = spec.messages();
        String model = spec.model();
        String size = spec.size();
        String negativePrompt = spec.negativePrompt();
        int n = spec.n();
        boolean promptExtend = spec.promptExtend();
        boolean watermark = spec.watermark();
        int seed = spec.seed();
        Map<String, Object> kwargs = spec.kwargs();
        List<Map<String, Object>> contentList = validateImageContent(messages);

        String resolvedModel = model != null ? model : modelConfig.getModelName();
        Map<String, Object> apiParams = buildImageParams(
                contentList, resolvedModel, size, negativePrompt, n, promptExtend, watermark, seed, kwargs);
        Map<String, Object> responseMap = callDashScopeApi(apiParams);

        // Extract image URLs
        List<String> imageUrls = collectImageUrls(responseMap);

        if (imageUrls.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "No images returned from DashScope API.");
        }

        LOG.info("DashScope image generation succeeded. Generated {} image(s).", imageUrls.size());

        return ImageGenerationResponse.builder()
                .model(resolvedModel)
                .images(imageUrls)
                .build();
    }

    /**
     * 从 DashScope 图片生成响应中收集所有图片 URL。
     *
     * @param responseMap DashScope 响应体
     * @return 按响应中出现的顺序收集到的图片 URL 列表；无有效输出时返回空列表
     */
    @SuppressWarnings("unchecked")
    private static List<String> collectImageUrls(Map<String, Object> responseMap) {
        List<String> imageUrls = new ArrayList<>();
        Map<String, Object> output = (Map<String, Object>) responseMap.get("output");
        if (output == null) {
            return imageUrls;
        }
        List<Map<String, Object>> choices = (List<Map<String, Object>>) output.get("choices");
        if (choices == null) {
            return imageUrls;
        }
        for (Map<String, Object> choice : choices) {
            imageUrls.addAll(collectChoiceImageUrls(choice));
        }
        return imageUrls;
    }

    /**
     * 从单个 choice 中收集图片 URL。
     *
     * @param choice 响应 choices 数组中的单个元素
     * @return 该 choice 内的图片 URL 列表；结构缺失时返回空列表
     */
    @SuppressWarnings("unchecked")
    private static List<String> collectChoiceImageUrls(Map<String, Object> choice) {
        List<String> imageUrls = new ArrayList<>();
        Map<String, Object> message = (Map<String, Object>) choice.get("message");
        if (message == null) {
            return imageUrls;
        }
        List<Map<String, Object>> contentItems = (List<Map<String, Object>>) message.get("content");
        if (contentItems == null) {
            return imageUrls;
        }
        for (Map<String, Object> ci : contentItems) {
            if (ci.containsKey("image")) {
                imageUrls.add(ci.get("image").toString());
            }
        }
        return imageUrls;
    }

    /** 组装图片生成请求参数；kwargs 最后覆盖。 */
    private Map<String, Object> buildImageParams(List<Map<String, Object>> contentList, String resolvedModel,
            String size, String negativePrompt, int n, boolean promptExtend, boolean watermark,
            int seed, Map<String, Object> kwargs) {
        Map<String, Object> apiParams = new LinkedHashMap<>();
        apiParams.put("model", resolvedModel);
        apiParams.put("messages", List.of(Map.of("role", "user", "content", contentList)));
        apiParams.put("result_format", "message");
        apiParams.put("stream", false);
        apiParams.put("watermark", watermark);
        apiParams.put("prompt_extend", promptExtend);
        apiParams.put("size", size != null ? size : "1664*928");
        apiParams.put("n", n);
        if (negativePrompt != null) {
            apiParams.put("negative_prompt", negativePrompt);
        }
        if (seed != 0) {
            apiParams.put("seed", seed);
        }
        if (kwargs != null) {
            apiParams.putAll(kwargs);
        }
        LOG.info("Calling DashScope image generation API with model: {}, size: {}",
                resolvedModel, apiParams.get("size"));
        return apiParams;
    }


    /** 校验图片生成入参并展开 content 列表（恰一条消息、至少一段文本、最多三张图）。 */
    private static List<Map<String, Object>> validateImageContent(List<UserMessage> messages) {
        if (messages == null || messages.size() != 1) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Image generation requires exactly one message, but got "
                            + (messages == null ? 0 : messages.size()) + ".");
        }
        List<Map<String, Object>> contentList = new ArrayList<>();
        int[] counts = buildContentList(messages.get(0).getContent(), contentList);
        if (counts[0] == 0) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Image generation requires at least one text prompt.");
        }
        if (counts[1] > 3) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Image generation supports at most 3 input images, but got " + counts[1] + ".");
        }
        return contentList;
    }


    /**
     * 把消息内容展开成 {@code [{text}|{image}]} 列表。
     *
     * @return 长度为 2 的数组：[文本片段数, 图片片段数]
     */
    private static int[] buildContentList(Object content, List<Map<String, Object>> contentList) {
        int textCount = 0;
        int imageCount = 0;
        if (content instanceof String s) {
            contentList.add(Map.of("text", s));
            return new int[] {1, 0};
        }
        if (!(content instanceof List<?> list)) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Message content must be string or list.");
        }
        for (Object item : list) {
            if (item instanceof String s) {
                contentList.add(Map.of("text", s));
                textCount++;
                continue;
            }
            if (!(item instanceof Map<?, ?> map)) {
                throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                        "error_msg", "Content item must be string or map.");
            }
            if (map.containsKey("text")) {
                contentList.add(Map.of("text", map.get("text")));
                textCount++;
            } else if (map.containsKey("image")) {
                contentList.add(Map.of("image", map.get("image")));
                imageCount++;
            } else {
                throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                        "error_msg", "Content dict must contain 'text' or 'image' key.");
            }
        }
        return new int[] {textCount, imageCount};
    }


    @Override
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public AudioGenerationResponse generateSpeech(List<UserMessage> messages,
                                                  String model,
                                                  String voice,
                                                  String languageType,
                                                  Map<String, Object> kwargs) throws Exception {
        if (messages == null || messages.isEmpty() || messages.size() > 1) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Speech generation requires exactly one message.");
        }

        UserMessage msg = messages.get(0);
        Object content = msg.getContent();
        if (!(content instanceof String text) || text.isBlank()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Speech generation requires non-empty text content.");
        }

        String resolvedModel = model != null ? model : modelConfig.getModelName();
        String resolvedVoice = voice != null ? voice : "Cherry";
        String resolvedLanguage = languageType != null ? languageType : "Auto";

        Map<String, Object> apiParams = new LinkedHashMap<>();
        apiParams.put("model", resolvedModel);
        apiParams.put("text", text);
        apiParams.put("voice", resolvedVoice);
        apiParams.put("language_type", resolvedLanguage);
        if (kwargs != null) {
            apiParams.putAll(kwargs);
        }

        LOG.info("Calling DashScope speech generation API with model: {}, voice: {}, language: {}",
                resolvedModel, resolvedVoice, resolvedLanguage);

        Map<String, Object> responseMap = callDashScopeApi(apiParams);

        SpeechAudio audio = extractAudio(responseMap);
        if (audio.url() == null && audio.data() == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "No audio URL or data returned from DashScope API.");
        }
        LOG.info("DashScope speech generation succeeded. Audio format: {}, URL present: {}, Data present: {}",
                audio.format().isEmpty() ? "unknown" : audio.format(),
                audio.url() != null, audio.data() != null);
        return AudioGenerationResponse.builder()
                .model(resolvedModel)
                .audioUrl(audio.url())
                .audioData(audio.data())
                .format(audio.format().isEmpty() ? null : audio.format())
                .build();
    }

    /** 语音生成结果里的 url / data / format 三元组。 */
    private record SpeechAudio(String url, byte[] data, String format) {
    }

    /** 从 DashScope 响应里解析音频信息；缺失时各字段为 null。 */
    @SuppressWarnings("unchecked")
    private static SpeechAudio extractAudio(Map<String, Object> responseMap) {
        Object output = responseMap.get("output");
        if (!(output instanceof Map<?, ?> outputMap)) {
            return new SpeechAudio(null, null, null);
        }
        Object audio = outputMap.get("audio");
        if (!(audio instanceof Map<?, ?> audioInfo)) {
            return new SpeechAudio(null, null, null);
        }
        String url = asString(audioInfo.get("url"));
        byte[] data = null;
        Object dataObj = audioInfo.get("data");
        if (dataObj instanceof String s) {
            data = s.getBytes(StandardCharsets.UTF_8);
        } else if (dataObj instanceof byte[] b) {
            data = b;
        }
        return new SpeechAudio(url, data, audioFormatOf(url));
    }

    /** 按 URL 后缀推断音频格式；无法识别返回空串。 */
    private static String audioFormatOf(String url) {
        if (url == null) {
            return "";
        }
        String format = "";
        if (url.endsWith(".wav")) {
            format = "wav";
        } else if (url.endsWith(".mp3")) {
            format = "mp3";
        } else if (url.endsWith(".pcm")) {
            format = "pcm";
        }
        return format;
    }


    @Override
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public VideoGenerationResponse generateVideo(Model.VideoGenSpec spec) throws Exception {
        List<UserMessage> messages = spec.messages();
        if (messages == null || messages.size() != 1) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Video generation requires exactly one message, but got "
                            + (messages == null ? 0 : messages.size()) + ".");
        }

        UserMessage msg = messages.get(0);
        Object content = msg.getContent();
        if (!(content instanceof String prompt) || prompt.isBlank()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "Video generation requires non-empty text content.");
        }

        String model = spec.model();
        String resolvedModel = model != null ? model : modelConfig.getModelName();

        Map<String, Object> apiParams = buildVideoRequestParams(spec, resolvedModel, prompt);

        Map<String, Object> responseMap = callDashScopeApi(apiParams);

        return buildVideoResponse(responseMap, resolvedModel);
    }

    /**
     * 组装 DashScope 视频生成请求参数；kwargs 最后覆盖，是否带首帧图片决定尺寸参数与日志分支。
     *
     * @param spec          视频生成入参
     * @param resolvedModel 解析后的模型名
     * @param prompt        已校验的非空提示词
     * @return 可直接提交给 DashScope 的请求参数
     */
    private Map<String, Object> buildVideoRequestParams(Model.VideoGenSpec spec,
                                                        String resolvedModel,
                                                        String prompt) {
        Map<String, Object> apiParams = new LinkedHashMap<>();
        apiParams.put("model", resolvedModel);
        apiParams.put("prompt", prompt);
        apiParams.put("prompt_extend", spec.promptExtend());
        apiParams.put("watermark", spec.watermark());
        apiParams.put("duration", spec.duration());

        if (spec.negativePrompt() != null) {
            apiParams.put("negative_prompt", spec.negativePrompt());
        }
        if (spec.seed() != null) {
            apiParams.put("seed", spec.seed());
        }
        if (spec.audioUrl() != null) {
            apiParams.put("audio_url", spec.audioUrl());
        }

        putVideoFrameParams(apiParams, spec, resolvedModel);

        if (spec.kwargs() != null) {
            apiParams.putAll(spec.kwargs());
        }
        return apiParams;
    }

    /**
     * 按是否提供首帧图片写入 img_url 与分辨率/尺寸参数，并记录对应的调用日志。
     *
     * @param apiParams     已组装好的请求参数，原地写入
     * @param spec          视频生成入参
     * @param resolvedModel 解析后的模型名，仅用于日志
     */
    private static void putVideoFrameParams(Map<String, Object> apiParams,
                                            Model.VideoGenSpec spec,
                                            String resolvedModel) {
        String size = spec.size();
        String resolution = spec.resolution();
        String imgUrl = spec.imgUrl();
        if (imgUrl == null) {
            putFirstNonNull(apiParams, "size", size, "resolution", resolution);
            LOG.info("Calling DashScope text-to-video generation API with model: {}, size: {}, duration: {}",
                    resolvedModel, size != null ? size : resolution, spec.duration());
            return;
        }
        apiParams.put("img_url", imgUrl);
        putFirstNonNull(apiParams, "resolution", resolution, "size", size);
        LOG.info("Calling DashScope image-to-video generation API with model: {}, resolution: {}, duration: {}",
                resolvedModel, resolution != null ? resolution : size, spec.duration());
    }

    /**
     * 把首个非空值写入请求参数，主参数缺失时退回到备用参数。
     *
     * @param apiParams   请求参数，原地写入
     * @param primaryKey  主参数名
     * @param primary     主参数值，可能为 null
     * @param fallbackKey 备用参数名
     * @param fallback    备用参数值，可能为 null
     */
    private static void putFirstNonNull(Map<String, Object> apiParams,
                                        String primaryKey,
                                        Object primary,
                                        String fallbackKey,
                                        Object fallback) {
        if (primary != null) {
            apiParams.put(primaryKey, primary);
        } else if (fallback != null) {
            apiParams.put(fallbackKey, fallback);
        }
    }

    /** 解析 DashScope 视频生成响应并组装返回对象。 */
    private VideoGenerationResponse buildVideoResponse(Map<String, Object> responseMap, String resolvedModel) {
        // Extract video info
        String videoUrl = null;
        Double videoDuration = null;
        String videoResolution = null;

        Map<String, Object> output = (Map<String, Object>) responseMap.get("output");
        if (output != null) {
            videoUrl = asString(output.get("video_url"));
        }

        Map<String, Object> usage = (Map<String, Object>) responseMap.get("usage");
        if (usage != null) {
            Object dur = usage.get("duration");
            if (dur == null) {
                dur = usage.get("output_video_duration");
            }
            if (dur instanceof Number num) {
                videoDuration = num.doubleValue();
            }
            videoResolution = asString(usage.get("size"));
        }

        if (videoUrl == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "No video URL returned from DashScope API.");
        }

        LOG.info("DashScope video generation succeeded.");

        return VideoGenerationResponse.builder()
                .model(resolvedModel)
                .videoUrl(videoUrl)
                .duration(videoDuration)
                .resolution(videoResolution)
                .format("mp4")
                .build();
    }


    @SuppressWarnings("unchecked")
    private Map<String, Object> callDashScopeApi(Map<String, Object> apiParams) throws Exception {
        String body = MAPPER.writeValueAsString(apiParams);
        String apiBase = modelClientConfig.getApiBase().replaceAll("/+$", "");

        HttpRequest.Builder request = HttpRequest.newBuilder()
                .uri(URI.create(apiBase + "/services/aigc/multimodal-generation/generation"))
                .timeout(Duration.ofSeconds(120));
        applyConfiguredHeaders(request, true);
        request.POST(HttpRequest.BodyPublishers.ofString(body, StandardCharsets.UTF_8));

        HttpResponse<String> response = multiModalHttpClient.send(request.build(),
                HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));

        Map<String, Object> responseMap = MAPPER.readValue(response.body(), Map.class);

        // Check for error in response
        Object statusCode = responseMap.get("status_code");
        if (statusCode instanceof Number num && num.intValue() != 200) {
            String errorMsg = "DashScope API failed. HTTP status: " + num.intValue()
                    + ", Error code: " + responseMap.get("code")
                    + ", Error message: " + responseMap.get("message");
            LOG.error(errorMsg);
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", errorMsg);
        }

        if (response.statusCode() < 200 || response.statusCode() >= 300) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "DashScope API HTTP error: " + response.statusCode() + " - " + response.body());
        }

        return responseMap;
    }

    private static String asString(Object value) {
        return value instanceof String s ? s : null;
    }
}
