/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.foundation.llm;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.reactive.ReactiveAdapters;
import com.openjiuwen.core.foundation.llm.model_clients.BaseModelClient;
import com.openjiuwen.core.foundation.llm.model_clients.DefaultModelClientFactories;
import com.openjiuwen.core.foundation.llm.output_parsers.BaseOutputParser;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.AudioGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.ServiceLoader;

import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * Thin-delegator skeleton for {@code Model} (signature-mirrored).
 * <p>
 * Public API signatures mirror agent-core-java's {@code Model} verbatim so that
 * consumers (e.g. {@code ReactLoop}) compile/override unchanged. Method bodies
 * delegate the actual LLM call to the configured {@link BaseModelClient}; the
 * client factory registry mirrors the source (ServiceLoader + built-in
 * factories registered via {@link DefaultModelClientFactories#ensureRegistered()}).
 * <p>
 * <b>Phase 3c state:</b> the delegator surface compiles and wires the client
 * factory registry exactly like the source. The concrete model client
 * implementations ({@code OpenAiModelClientFactory} &amp; friends + the
 * {@code BaseModelClient} subclasses) are ported as needed in Phase 3d; until
 * then, calls on paths that lack a ported client raise
 * {@link UnsupportedOperationException}.
 */
public class Model {

    /**
     * SPI-based registry for model client factories.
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

    public Model(ModelClientConfig modelClientConfig, ModelRequestConfig modelConfig) {
        if (modelClientConfig == null) {
            throw ErrorHelper.buildError(StatusCode.MODEL_SERVICE_CONFIG_ERROR,
                    "error_msg", "model client config is none");
        }
        this.modelClientConfig = modelClientConfig;
        this.modelConfig = modelConfig;
        this.client = createModelClient(modelClientConfig);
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

    public AssistantMessage invoke(Object messages,
                                   Object tools,
                                   Float temperature,
                                   Float topP,
                                   String model,
                                   Integer maxTokens,
                                   String stop,
                                   BaseOutputParser outputParser,
                                   Float timeout,
                                   Map<String, Object> kwargs) throws Exception {
        return client.invoke(messages, tools, temperature, topP, model, maxTokens,
                stop, outputParser, timeout, kwargs);
    }

    public Iterator<AssistantMessageChunk> stream(Object messages,
                                                  Object tools,
                                                  Float temperature,
                                                  Float topP,
                                                  String model,
                                                  Integer maxTokens,
                                                  String stop,
                                                  BaseOutputParser outputParser,
                                                  Float timeout,
                                                  Map<String, Object> kwargs) throws Exception {
        return client.stream(messages, tools, temperature, topP, model, maxTokens,
                stop, outputParser, timeout, kwargs);
    }

    public ImageGenerationResponse generateImage(List<UserMessage> messages,
                                                 String model,
                                                 String size,
                                                 String negativePrompt,
                                                 int n,
                                                 boolean promptExtend,
                                                 boolean watermark,
                                                 int seed,
                                                 Map<String, Object> kwargs) throws Exception {
        return client.generateImage(messages, model, size, negativePrompt, n,
                promptExtend, watermark, seed, kwargs);
    }

    public AudioGenerationResponse generateSpeech(List<UserMessage> messages,
                                                  String model,
                                                  String voice,
                                                  String languageType,
                                                  Map<String, Object> kwargs) throws Exception {
        return client.generateSpeech(messages, model, voice, languageType, kwargs);
    }

    public VideoGenerationResponse generateVideo(List<UserMessage> messages,
                                                 String imgUrl,
                                                 String audioUrl,
                                                 String model,
                                                 String size,
                                                 String resolution,
                                                 int duration,
                                                 boolean promptExtend,
                                                 boolean watermark,
                                                 String negativePrompt,
                                                 Integer seed,
                                                 Map<String, Object> kwargs) throws Exception {
        return client.generateVideo(messages, imgUrl, audioUrl, model, size, resolution,
                duration, promptExtend, watermark, negativePrompt, seed, kwargs);
    }

    public Mono<AssistantMessage> invokeAsync(Object messages,
                                              Object tools,
                                              Float temperature,
                                              Float topP,
                                              String model,
                                              Integer maxTokens,
                                              String stop,
                                              BaseOutputParser outputParser,
                                              Float timeout,
                                              Map<String, Object> kwargs) {
        return ReactiveAdapters.fromCallable(() -> invoke(messages, tools, temperature, topP, model,
                maxTokens, stop, outputParser, timeout, kwargs));
    }

    public Flux<AssistantMessageChunk> streamAsync(Object messages,
                                                   Object tools,
                                                   Float temperature,
                                                   Float topP,
                                                   String model,
                                                   Integer maxTokens,
                                                   String stop,
                                                   BaseOutputParser outputParser,
                                                   Float timeout,
                                                   Map<String, Object> kwargs) {
        return ReactiveAdapters.fromAutoCloseableIterator(() -> stream(messages, tools, temperature, topP, model,
                maxTokens, stop, outputParser, timeout, kwargs));
    }
}
