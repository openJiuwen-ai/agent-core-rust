/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.foundation.llm;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.foundation.llm.model_clients.BaseModelClient;
import com.openjiuwen.core.foundation.llm.model_clients.DefaultModelClientFactories;
import com.openjiuwen.core.foundation.llm.output_parsers.BaseOutputParser;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.AudioGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.jni.JniModelClient;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.ServiceLoader;

/**
 * Thin-delegator skeleton for {@code Model} (signature-mirrored).
 * <p>
 * Public API signatures mirror agent-core-java's {@code Model} verbatim so that
 * consumers (e.g. {@code ReactLoop}) compile/override unchanged.
 * <p>
 * <b>Phase 3d state:</b> the LLM behavior is sunk to Rust. The constructor
 * builds a Rust {@code Model} via {@link JniModelClient} (which resolves the
 * provider's {@code BaseModelClient} through the Rust {@code FACTORIES}
 * registry — OpenAI / OpenRouter / SiliconFlow / DeepSeek / DashScope /
 * intelli_router as OpenAI-compatible — and stores an {@code Arc<Model>}
 * handle). {@link #invoke} and {@link #stream} serialize the messages / tools
 * to JSON, pack any per-call overrides (temperature / top_p / max_tokens / stop
 * / model) into a {@link ModelRequestConfig}, cross JNI, and deserialize the
 * JSON result back to {@link AssistantMessage} / {@link AssistantMessageChunk}.
 * The actual HTTP call + streaming + chunk merge run in Rust on the tokio
 * runtime — no LLM behavioral logic lives in Java (core rule). The legacy Java
 * {@code ModelClientFactory} SPI + {@link BaseModelClient} surface is kept
 * around only for the image / speech / video generation paths that Rust does
 * not yet expose; those still throw {@link UnsupportedOperationException}.
 */
public class Model {

    private static final ObjectMapper JSON_MAPPER = new ObjectMapper()
            // The Rust side's AssistantMessage schema carries a few fields the
            // Java side doesn't (prompt_token_ids / completion_token_ids /
            // logprobs). Ignore unknowns so the cross-JNI deserialize succeeds.
            .disable(com.fasterxml.jackson.databind.DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES);

    /**
     * SPI-based registry for model client factories (legacy image / speech / video paths).
     */
    public interface ModelClientFactory {
        String providerName();

        BaseModelClient create(ModelRequestConfig modelConfig, ModelClientConfig clientConfig);
    }

    private static final Map<String, ModelClientFactory> FACTORY_REGISTRY = new LinkedHashMap<>();

    static {
        for (ModelClientFactory f : ServiceLoader.load(ModelClientFactory.class)) {
            FACTORY_REGISTRY.put(f.providerName(), f);
        }
        DefaultModelClientFactories.ensureRegistered();
    }

    public static void registerFactory(ModelClientFactory factory) {
        FACTORY_REGISTRY.put(factory.providerName(), factory);
    }

    private final ModelRequestConfig modelConfig;
    private final ModelClientConfig modelClientConfig;
    private final BaseModelClient client;
    private final JniModelClient jniModelClient;

    public Model(ModelClientConfig modelClientConfig, ModelRequestConfig modelConfig) {
        if (modelClientConfig == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config is none");
        }
        this.modelClientConfig = modelClientConfig;
        this.modelConfig = modelConfig;
        // The legacy client is built for image/speech/video only — failure here
        // (no registered Java factory) does not block the Rust LLM sink. We
        // defer the throw to those generation paths so invoke/stream still work.
        BaseModelClient legacyClient;
         {
            legacyClient = createModelClient(modelClientConfig);
        } 
        this.client = legacyClient;
        // Build the Rust Model sink (this is where the real provider client
        // — OpenAI-compatible HTTP — is constructed). Failure here is fatal:
        // invoke/stream have no other path.
        try {
            String clientConfigJson = JSON_MAPPER.writeValueAsString(modelClientConfig);
            String requestConfigJson = modelConfig == null ? "" : JSON_MAPPER.writeValueAsString(modelConfig);
            this.jniModelClient = new JniModelClient(clientConfigJson, requestConfigJson);
        } catch (JsonProcessingException t) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "failed to build Rust model sink: " + t.getMessage());
        }
    }

    public ModelRequestConfig getModelConfig() {
        return modelConfig;
    }

    public ModelClientConfig getModelClientConfig() {
        return modelClientConfig;
    }

    private BaseModelClient createModelClient(ModelClientConfig config) {
        if (config.getClientProvider() == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config client_provider is none");
        }
        if (config.getClientId() == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config client_id is none");
        }
        String provider = config.getClientProvider().strip();
        ModelClientFactory factory = FACTORY_REGISTRY.get(provider);
        if (factory == null) {
            String lowerProvider = provider.toLowerCase(Locale.ROOT);
            for (Map.Entry<String, ModelClientFactory> entry : FACTORY_REGISTRY.entrySet()) {
                if (entry.getKey().toLowerCase(Locale.ROOT).equals(lowerProvider)) {
                    factory = entry.getValue();
                    break;
                }
            }
        }
        if (factory == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_PROVIDER_INVALID,
                    "error_msg", "unavailable model provider: " + config.getClientProvider()
                            + ",and available providers are: " + FACTORY_REGISTRY.keySet());
        }
        return factory.create(modelConfig, config);
    }

    // ==================== Delegation Methods ====================

    /** invoke/stream 的入参：消息、工具、采样参数与输出解析器。 */
    public record CallSpec(Object messages, Object tools, Float temperature, Float topP, String model,
            Integer maxTokens, String stop, BaseOutputParser outputParser, Float timeout,
            Map<String, Object> kwargs) {
    }

    public AssistantMessage invoke(CallSpec spec) throws Exception {
        Object messages = spec.messages();
        Object tools = spec.tools();
        Float temperature = spec.temperature();
        Float topP = spec.topP();
        String model = spec.model();
        Integer maxTokens = spec.maxTokens();
        String stop = spec.stop();
        // Serialize messages / tools to JSON (Rust consumes Rust schema types).
        List<BaseMessage> messageList = toBaseMessageList(messages);
        String messagesJson = JSON_MAPPER.writeValueAsString(messageList);
        String toolsJson = toolsToJson(tools);
        String overrideConfigJson = buildOverrideConfigJson(temperature, topP, model, maxTokens, stop);
        String modelName = model != null ? model : "";

        String resultJson = jniModelClient.invoke(messagesJson, toolsJson, modelName, overrideConfigJson);
        if (resultJson == null || resultJson.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "Rust model invoke returned empty result");
        }
        // The Rust bridge returns either the AssistantMessage JSON or an
        // {"error":..., "code":...} object on failure.
        try {
            return JSON_MAPPER.readValue(resultJson, AssistantMessage.class);
        } catch (com.fasterxml.jackson.core.JsonProcessingException parseErr) {
            // Likely an error object — extract the message.
            String errMsg;
            try {
                com.fasterxml.jackson.databind.JsonNode node = JSON_MAPPER.readTree(resultJson);
                com.fasterxml.jackson.databind.JsonNode errNode = node.get("error");
                errMsg = errNode != null && !errNode.isNull() ? errNode.asText() : resultJson;
            } catch (JsonProcessingException ignored) {
                errMsg = resultJson;
            }
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "Rust model invoke failed: " + errMsg);
        }
    }

    public Iterator<AssistantMessageChunk> stream(CallSpec spec) throws Exception {
        Object messages = spec.messages();
        Object tools = spec.tools();
        Float temperature = spec.temperature();
        Float topP = spec.topP();
        String model = spec.model();
        Integer maxTokens = spec.maxTokens();
        String stop = spec.stop();
        List<BaseMessage> messageList = toBaseMessageList(messages);
        String messagesJson = JSON_MAPPER.writeValueAsString(messageList);
        String toolsJson = toolsToJson(tools);
        String overrideConfigJson = buildOverrideConfigJson(temperature, topP, model, maxTokens, stop);
        String modelName = model != null ? model : "";

        String resultJson = jniModelClient.stream(messagesJson, toolsJson, modelName, overrideConfigJson);
        if (resultJson == null || resultJson.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "Rust model stream returned empty result");
        }
        List<AssistantMessageChunk> chunks;
        try {
            chunks = JSON_MAPPER.readValue(resultJson,
                    JSON_MAPPER.getTypeFactory().constructCollectionType(List.class, AssistantMessageChunk.class));
        } catch (com.fasterxml.jackson.core.JsonProcessingException parseErr) {
            String errMsg;
            try {
                com.fasterxml.jackson.databind.JsonNode node = JSON_MAPPER.readTree(resultJson);
                com.fasterxml.jackson.databind.JsonNode errNode = node.get("error");
                errMsg = errNode != null && !errNode.isNull() ? errNode.asText() : resultJson;
            } catch (JsonProcessingException ignored) {
                errMsg = resultJson;
            }
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "Rust model stream failed: " + errMsg);
        }
        return chunks.iterator();
    }

    /** 图片生成入参。 */
    public record ImageGenSpec(List<UserMessage> messages, String model, String size,
            String negativePrompt, int n, boolean promptExtend, boolean watermark, int seed,
            Map<String, Object> kwargs) {
    }

    public ImageGenerationResponse generateImage(ImageGenSpec spec) throws Exception {
        List<UserMessage> messages = spec.messages();
        String model = spec.model();
        String size = spec.size();
        String negativePrompt = spec.negativePrompt();
        int n = spec.n();
        boolean promptExtend = spec.promptExtend();
        boolean watermark = spec.watermark();
        int seed = spec.seed();
        Map<String, Object> kwargs = spec.kwargs();
        String messagesJson = JSON_MAPPER.writeValueAsString(messages);
        String modelName = model != null ? model : "";
        String negPrompt = negativePrompt != null ? negativePrompt : "";
        String resultJson = jniModelClient.generateImage(new JniModelClient.ImageReqSpec(messagesJson, modelName, size,
                negPrompt, n, promptExtend, watermark, seed));
        return parseGenerationResult(resultJson, ImageGenerationResponse.class, "generateImage");
    }

    public AudioGenerationResponse generateSpeech(List<UserMessage> messages,
                                                  String model,
                                                  String voice,
                                                  String languageType,
                                                  Map<String, Object> kwargs) throws Exception {
        String messagesJson = JSON_MAPPER.writeValueAsString(messages);
        String modelName = model != null ? model : "";
        String voiceArg = voice != null ? voice : "";
        String langType = languageType != null ? languageType : "";
        String resultJson = jniModelClient.generateSpeech(messagesJson, modelName, voiceArg, langType);
        return parseGenerationResult(resultJson, AudioGenerationResponse.class, "generateSpeech");
    }

        /** 视频生成入参。 */
    public record VideoGenSpec(List<UserMessage> messages, String imgUrl, String audioUrl, String model, String size, String resolution, int duration, boolean promptExtend, boolean watermark, String negativePrompt, Integer seed, Map<String, Object> kwargs) {
    }

public VideoGenerationResponse generateVideo(VideoGenSpec spec) throws Exception {
        List<UserMessage> messages = spec.messages();
        String imgUrl = spec.imgUrl();
        String audioUrl = spec.audioUrl();
        String model = spec.model();
        String size = spec.size();
        String resolution = spec.resolution();
        int duration = spec.duration();
        boolean promptExtend = spec.promptExtend();
        boolean watermark = spec.watermark();
        String negativePrompt = spec.negativePrompt();
        Integer seed = spec.seed();
        Map<String, Object> kwargs = spec.kwargs();
        String messagesJson = JSON_MAPPER.writeValueAsString(messages);
        String modelName = model != null ? model : "";
        String imgUrlArg = imgUrl != null ? imgUrl : "";
        String audioUrlArg = audioUrl != null ? audioUrl : "";
        String negPrompt = negativePrompt != null ? negativePrompt : "";
        int seedArg = seed != null ? seed : -1;
        String resultJson = jniModelClient.generateVideo(new JniModelClient.VideoReqSpec(messagesJson, imgUrlArg, audioUrlArg,
                modelName, size, resolution, duration, promptExtend, watermark, negPrompt, seedArg));
        return parseGenerationResult(resultJson, VideoGenerationResponse.class, "generateVideo");
    }

    // ==================== Sink Helpers ====================

    /**
     * Normalize the {@code messages} arg (String / List&lt;Map&gt; / List&lt;BaseMessage&gt;)
     * into a {@code List<BaseMessage>} the Rust side can deserialize. Plain maps
     * (OpenAI dict form) are wrapped into a BaseMessage so the JSON matches the
     * Rust {@code BaseMessage} schema.
     */
    @SuppressWarnings("unchecked")
    private static List<BaseMessage> toBaseMessageList(Object messages) {
        if (messages == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                    "error_msg", "The message sent to the llm cannot be empty.");
        }
        if (messages instanceof String s) {
            return List.of(new BaseMessage("user", s, null, null));
        }
        if (messages instanceof List<?> list) {
            if (list.isEmpty()) {
                throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                        "error_msg", "The message sent to the llm cannot be empty.");
            }
            List<BaseMessage> result = new ArrayList<>();
            for (Object item : list) {
                if (item instanceof BaseMessage bm) {
                    result.add(bm);
                } else if (item instanceof Map<?, ?> map) {
                    result.add(new BaseMessage(
                            asString(map.get("role")),
                            map.get("content"),
                            asString(map.get("name")),
                            (Map<String, Object>) map.get("metadata")));
                } else {
                    throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                            "error_msg", "Unsupported message item type: " + item.getClass());
                }
            }
            return result;
        }
        throw ErrorHelper.buildError(StatusCode.MODEL_INVOKE_PARAM_ERROR,
                "error_msg", "Unsupported message type: " + messages.getClass());
    }

    /**
     * Serialize the {@code tools} arg to JSON for the Rust bridge.
     * {@code null} / empty → empty string (Rust treats empty as "no tools").
     */
    @SuppressWarnings("unchecked")
    private static String toolsToJson(Object tools) throws com.fasterxml.jackson.core.JsonProcessingException {
        if (tools == null) {
            return "";
        }
        if (tools instanceof List<?> list) {
            if (list.isEmpty()) {
                return "";
            }
            if (list.get(0) instanceof Map) {
                return JSON_MAPPER.writeValueAsString(tools);
            }
            List<ToolInfo> toolInfos = new ArrayList<>();
            for (Object item : list) {
                if (item instanceof ToolInfo toolInfo) {
                    toolInfos.add(toolInfo);
                }
            }
            return JSON_MAPPER.writeValueAsString(toolInfos);
        }
        return "";
    }

    /**
     * Build a {@link ModelRequestConfig} JSON carrying the per-call overrides
     * (temperature / top_p / model / max_tokens / stop). Returns an empty string
     * when none of the overrides were set — the Rust side then falls back to the
     * build-time config the Model was constructed with.
     *
     * <p>Rust's {@code ModelRequestConfig} fields are {@code f64} / {@code Option}
     * with {@code #[serde(default)]}, so a partial override object still parses.
     * We always populate temperature/top_p (matching Java {@code buildRequestParams}
     * which sends them with default fallbacks) — Rust's {@code merge_request_config}
     * applies them only when an override object is present.
     */
    private static String buildOverrideConfigJson(Float temperature, Float topP,
                                                  String model, Integer maxTokens, String stop)
            throws com.fasterxml.jackson.core.JsonProcessingException {
        boolean hasTemp = temperature != null;
        boolean hasTopP = topP != null;
        boolean hasModel = model != null && !model.isEmpty();
        boolean hasMaxTokens = maxTokens != null;
        boolean hasStop = stop != null;
        if (!hasTemp && !hasTopP && !hasModel && !hasMaxTokens && !hasStop) {
            return "";
        }
        ModelRequestConfig cfg = new ModelRequestConfig();
        if (hasModel) {
            cfg.setModelName(model);
        }
        if (hasTemp) {
            cfg.setTemperature(temperature.doubleValue());
        }
        if (hasTopP) {
            cfg.setTopP(topP.doubleValue());
        }
        if (hasMaxTokens) {
            cfg.setMaxTokens(maxTokens);
        }
        if (hasStop) {
            cfg.setStop(stop);
        }
        return JSON_MAPPER.writeValueAsString(cfg);
    }

    /**
     * Parse a generation-result JSON from the Rust bridge into the given
     * response type. Mirrors the error handling in {@link #invoke} / {@link #stream}:
     * on parse failure the JSON is assumed to be an {@code {"error":..., "code":...}}
     * object and the message is surfaced as {@code MODEL_CALL_FAILED}.
     */
    private <T> T parseGenerationResult(String resultJson, Class<T> type, String opName) throws Exception {
        if (resultJson == null || resultJson.isEmpty()) {
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "Rust model " + opName + " returned empty result");
        }
        try {
            return JSON_MAPPER.readValue(resultJson, type);
        } catch (com.fasterxml.jackson.core.JsonProcessingException parseErr) {
            String errMsg;
            try {
                com.fasterxml.jackson.databind.JsonNode node = JSON_MAPPER.readTree(resultJson);
                com.fasterxml.jackson.databind.JsonNode errNode = node.get("error");
                errMsg = errNode != null && !errNode.isNull() ? errNode.asText() : resultJson;
            } catch (JsonProcessingException ignored) {
                errMsg = resultJson;
            }
            throw ErrorHelper.buildError(StatusCode.MODEL_CALL_FAILED,
                    "error_msg", "Rust model " + opName + " failed: " + errMsg);
        }
    }

    private static String asString(Object value) {
        return value instanceof String s ? s : null;
    }
}
