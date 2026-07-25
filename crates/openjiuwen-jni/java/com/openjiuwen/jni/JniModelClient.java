package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;

/**
 * JNI bridge for the Rust LLM {@code Model} (step 3d-1).
 *
 * <p>This is the LLM-behavior sink: the Java {@link com.openjiuwen.core.foundation.llm.Model}
 * wrapper builds a {@code JniModelClient} handle in its constructor (delegating the
 * Rust {@code Model::new} provider resolution + {@code BaseModelClient} construction
 * to Rust) and then routes {@code invoke} / {@code stream} through this bridge. The
 * actual HTTP call + chunk merge + token streaming all run in Rust on the tokio
 * runtime — the Java side only serializes the messages / tools to JSON, hands them
 * to the native method, and deserializes the JSON result. No LLM behavioral logic
 * lives in Java (core rule: Rust implements behavior, Java is a thin delegation
 * glue layer).
 *
 * <p>Handle model (mirrors {@link JniControllerAgent} / {@link JniReActAgent}):
 * {@link #nativeCreate(String, String)} returns {@code {"handle":"model_N"}}, the
 * Rust side keeps the {@code Arc<Model>} in a process-global registry keyed by that
 * id, and every subsequent call carries the handle. {@link #nativeDestroy(String)}
 * drops it. {@link Object#finalize()} destroys the handle when the wrapper is GC'd.
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeCreate(clientConfigJson, requestConfigJson)} — JSON of
 *       {@link com.openjiuwen.core.foundation.llm.schema.ModelClientConfig} and
 *       optional {@link com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig}
 *       (empty / null string falls back to Rust default)</li>
 *   <li>{@code nativeInvoke(handle, messagesJson, toolsJson, modelName)} —
 *       JSON array of {@link com.openjiuwen.core.foundation.llm.schema.BaseMessage},
 *       optional JSON array of {@link com.openjiuwen.core.foundation.tool.schema.ToolInfo},
 *       optional model-name override (empty string → use config default)</li>
 *   <li>returns {@link com.openjiuwen.core.foundation.llm.schema.AssistantMessage} JSON,
 *       or an error object {@code {"error":..., "code":...}}</li>
 *   <li>{@code nativeStream(handle, messagesJson, toolsJson, modelName)} — same inputs,
 *       returns a JSON array of {@link com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk}
 *       (collected; true callback streaming is a follow-up)</li>
 *   <li>{@code nativeDestroy(handle)} — drops the Rust {@code Arc<Model>}</li>
 * </ul>
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad} via
 * {@code register_model_methods}. Until then they are unlinked, so a call raises
 * {@link UnsatisfiedLinkError}; the Java wrapper surfaces that as a regular failure.
 */
public final class JniModelClient {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    static {
        NativeLibLoader.load();
    }

    private final String handle;

    public JniModelClient(String clientConfigJson, String requestConfigJson) {
        String resultJson = nativeCreate(clientConfigJson, requestConfigJson);
        this.handle = parseHandle(resultJson);
    }

    /**
     * Build a Rust {@code Model} and register it in the Rust handle registry.
     *
     * @param clientConfigJson  JSON of {@code ModelClientConfig}
     * @param requestConfigJson JSON of {@code ModelRequestConfig} (null / empty → default)
     * @return {@code {"handle":"model_N"}} JSON, or an error object
     */
    private static native String nativeCreate(String clientConfigJson, String requestConfigJson);

    /**
     * Invoke the Rust {@code Model} (non-streaming).
     *
     * @param handle             the registry handle from {@link #nativeCreate}
     * @param messagesJson       JSON array of {@code BaseMessage}
     * @param toolsJson          JSON array of {@code ToolInfo} (null / empty → no tools)
     * @param modelName          model-name override (null / empty → use config default)
     * @param overrideConfigJson JSON of {@code ModelRequestConfig} carrying per-call
     *                           overrides (temperature / top_p / max_tokens / stop /
     *                           model_name); null / empty → use build-time config
     * @return {@code AssistantMessage} JSON, or an error object
     */
    public static native String nativeInvoke(String handle, String messagesJson,
                                             String toolsJson, String modelName,
                                             String overrideConfigJson);

    /**
     * Stream the Rust {@code Model} — collects all chunks into a JSON array.
     *
     * @param handle             the registry handle from {@link #nativeCreate}
     * @param messagesJson       JSON array of {@code BaseMessage}
     * @param toolsJson          JSON array of {@code ToolInfo} (null / empty → no tools)
     * @param modelName          model-name override (null / empty → use config default)
     * @param overrideConfigJson JSON of {@code ModelRequestConfig} carrying per-call
     *                           overrides; null / empty → use build-time config
     * @return JSON array of {@code AssistantMessageChunk}, or an error object
     */
    public static native String nativeStream(String handle, String messagesJson,
                                            String toolsJson, String modelName,
                                            String overrideConfigJson);

    /**
     * Generate an image via the Rust {@code Model} (non-streaming).
     *
     * @param handle         the registry handle from {@link #nativeCreate}
     * @param messagesJson   JSON array of {@link com.openjiuwen.core.foundation.llm.schema.BaseMessage}
     * @param model          model-name override (null / empty -> use config default)
     * @param size           image size, e.g. {@code "1024x1024"}
     * @param negativePrompt negative prompt (may be empty)
     * @param n              number of images
     * @param promptExtend   whether to extend the prompt
     * @param watermark      whether to add a watermark
     * @param seed           generation seed
     * @return {@link com.openjiuwen.core.foundation.llm.schema.ImageGenerationResponse} JSON,
     *         or an error object
     */
    public static native String nativeGenerateImage(String handle, String messagesJson,
                                                    String model, String size,
                                                    String negativePrompt, int n,
                                                    boolean promptExtend, boolean watermark,
                                                    int seed);

    /**
     * Generate speech audio via the Rust {@code Model} (non-streaming).
     *
     * @param handle       the registry handle from {@link #nativeCreate}
     * @param messagesJson JSON array of {@link com.openjiuwen.core.foundation.llm.schema.BaseMessage}
     * @param model        model-name override (null / empty -> use config default)
     * @param voice        voice id
     * @param languageType language type
     * @return {@link com.openjiuwen.core.foundation.llm.schema.AudioGenerationResponse} JSON,
     *         or an error object
     */
    public static native String nativeGenerateSpeech(String handle, String messagesJson,
                                                     String model, String voice,
                                                     String languageType);

    /**
     * Generate video via the Rust {@code Model} (non-streaming).
     *
     * @param handle         the registry handle from {@link #nativeCreate}
     * @param messagesJson   JSON array of {@link com.openjiuwen.core.foundation.llm.schema.BaseMessage}
     * @param imgUrl         reference image url (may be empty)
     * @param audioUrl       reference audio url (may be empty)
     * @param model          model-name override (null / empty -> use config default)
     * @param size           video size
     * @param resolution     video resolution
     * @param duration       duration in seconds
     * @param promptExtend   whether to extend the prompt
     * @param watermark      whether to add a watermark
     * @param negativePrompt negative prompt (may be empty)
     * @param seed           generation seed (negative -> Rust treats as {@code None})
     * @return {@link com.openjiuwen.core.foundation.llm.schema.VideoGenerationResponse} JSON,
     *         or an error object
     */
    public static native String nativeGenerateVideo(String handle, String messagesJson,
                                                    String imgUrl, String audioUrl,
                                                    String model, String size,
                                                    String resolution, int duration,
                                                    boolean promptExtend, boolean watermark,
                                                    String negativePrompt, int seed);

    /**
     * Drop the Rust {@code Arc<Model>} from the registry.
     *
     * @param handle the registry handle from {@link #nativeCreate}
     */
    public static native void nativeDestroy(String handle);

    public String getHandle() {
        return handle;
    }

    /**
     * Invoke with this wrapper's handle — convenience for the {@code Model} delegation path.
     */
    public String invoke(String messagesJson, String toolsJson, String modelName,
                         String overrideConfigJson) {
        return nativeInvoke(handle, messagesJson, toolsJson, modelName, overrideConfigJson);
    }

    /**
     * Stream with this wrapper's handle — convenience for the {@code Model} delegation path.
     */
    public String stream(String messagesJson, String toolsJson, String modelName,
                         String overrideConfigJson) {
        return nativeStream(handle, messagesJson, toolsJson, modelName, overrideConfigJson);
    }

    /**
     * Generate an image with this wrapper's handle - convenience for the {@code Model} delegation path.
     */
    public String generateImage(String messagesJson, String model, String size,
                                String negativePrompt, int n, boolean promptExtend,
                                boolean watermark, int seed) {
        return nativeGenerateImage(handle, messagesJson, model, size, negativePrompt,
                n, promptExtend, watermark, seed);
    }

    /**
     * Generate speech with this wrapper's handle - convenience for the {@code Model} delegation path.
     */
    public String generateSpeech(String messagesJson, String model, String voice,
                                 String languageType) {
        return nativeGenerateSpeech(handle, messagesJson, model, voice, languageType);
    }

    /**
     * Generate video with this wrapper's handle - convenience for the {@code Model} delegation path.
     */
    public String generateVideo(String messagesJson, String imgUrl, String audioUrl,
                                String model, String size, String resolution, int duration,
                                boolean promptExtend, boolean watermark,
                                String negativePrompt, int seed) {
        return nativeGenerateVideo(handle, messagesJson, imgUrl, audioUrl, model, size,
                resolution, duration, promptExtend, watermark, negativePrompt, seed);
    }

    public void destroy() {
        if (handle != null) {
            nativeDestroy(handle);
        }
    }

    @Override
    protected void finalize() {
        destroy();
    }

    private static String parseHandle(String resultJson) {
        if (resultJson == null || resultJson.isEmpty()) {
            throw new RuntimeException("JniModelClient.nativeCreate returned empty result");
        }
        try {
            com.fasterxml.jackson.databind.JsonNode node = MAPPER.readTree(resultJson);
            com.fasterxml.jackson.databind.JsonNode err = node.get("error");
            if (err != null && !err.isNull()) {
                String msg = err.asText();
                com.fasterxml.jackson.databind.JsonNode code = node.get("code");
                throw new RuntimeException("JniModelClient native create failed"
                        + (code != null ? " (code " + code.asInt() + ")" : "") + ": " + msg);
            }
            com.fasterxml.jackson.databind.JsonNode h = node.get("handle");
            if (h == null || h.isNull()) {
                throw new RuntimeException("JniModelClient.nativeCreate returned no handle: " + resultJson);
            }
            return h.asText();
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new RuntimeException("JniModelClient.nativeCreate returned non-JSON: " + resultJson, e);
        }
    }
}
