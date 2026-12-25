package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import com.openjiuwen.core.multiagent.MultiAgentException;
import com.openjiuwen.jni.JniVoiceRuntime;

/**
 * Voice turn runtime for one {@link DuplexReActAgent}.
 *
 * <p>Agent orchestration is in Rust: ASR final starts a foreground voice turn,
 * the audio FC emits reject / answer / tool calls, tools execute through the
 * agent's registered {@code AbilityManager}, and the final TTS text is fed back
 * to DVM. Java only owns the transports (microphone, ASR WebSocket, TTS, DVM
 * HTTP session) and receives callbacks from {@link Listener}.
 *
 * <p>Event JSON types:
 * {@code STATE} ({@code state}), {@code REPLY} ({@code turnId,text,outcome}),
 * {@code REJECT} ({@code turnId,reason,outcome}), {@code ERROR} ({@code message}),
 * {@code TTS_SPEAK} ({@code text}), {@code TTS_STOP},
 * {@code DVM_FEED_TEXT} ({@code text}), {@code DVM_TEXT_END},
 * {@code INTERRUPT} ({@code sessionId,reason}), {@code TOOL_CALL} ({@code turnId,calls}),
 * {@code TOOL_RESULT} ({@code turnId,results}).
 */
public final class DuplexVoiceRuntime implements AutoCloseable {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** Receives async voice-runtime events. */
    @FunctionalInterface
    public interface Listener {
        void onEvent(String eventJson);
    }

    /** FC and turn configuration supplied by the host. */
    public static final class Config {
        public String fcEndpoint;
        public String fcApiKey = "";
        public String fcModel;
        public String fcSystemPrompt;
        /** Optional OpenAI-compatible tools schema JSON; attached to every FC round. */
        public String fcToolsJson = "";
        /** Round-1 user-text prefix injected by the host, e.g. source position. */
        public String fcUserTextPrefix = "";
        /**
         * Final summary-round system prompt supplied by the host, e.g. how to
         * broadcast merged results. Empty keeps the built-in generic prompt.
         */
        public String fcFinalAnswerPrompt = "";
        public long fcTimeoutMs = 90_000L;
        public double fcTemperature = 0.0;
        public Integer fcMaxTokens;
        /** 后继轮在工具续调前等待前一轮结果的毫秒数。 */
        public long mergeWindowMs = 4_000L;
        /** 保留旧配置字段，当前 JNI 只使用 mergeWindowMs。 */
        public long mergeExtendMs = 2_000L;
        public Integer maxUtteranceBytes;
        /** Max tool rounds per voice turn after the audio FC; default 3. */
        public int maxToolRounds = 3;
        /**
         * Optional compact-parser config JSON:
         * {@code {"toolAliases":{...},"argumentAliases":{...},
         * "rejectTools":[...],"allowedTools":[...]}}.
         */
        public String toolCallConfigJson = "";
        /** Debug only: dump the last WAV request to this app-private path. */
        public String debugAudioPath = "";
        /** Include history in round-1 audio/transcript FC. */
        public boolean includeHistoryInAudio = true;
        /**
         * When true, a normal tool-call round finishes without another model
         * round; the host broadcast layer renders the fixed template.
         */
        public boolean fcAnswerAfterTools = false;
        /** Retry with the ASR transcript when audio FC rejects. */
        public boolean textFallbackOnAudioReject = false;

        public Config(String fcEndpoint, String fcApiKey, String fcModel,
                      String fcSystemPrompt) {
            this.fcEndpoint = fcEndpoint;
            this.fcApiKey = fcApiKey == null ? "" : fcApiKey;
            this.fcModel = fcModel;
            this.fcSystemPrompt = fcSystemPrompt;
        }
    }

    private final long handle;
    private volatile boolean closed;

    private DuplexVoiceRuntime(long handle) {
        this.handle = handle;
    }

    /**
     * Attach a voice runtime to a live single duplex agent.
     *
     * <p>Agent 必须已注册。不同实例的监听器按原生句柄隔离。
     */
    public static DuplexVoiceRuntime attach(DuplexReActAgent agent, String sessionId,
                                            Config config) {
        if (agent == null || agent.getCard() == null
                || agent.getCard().getId() == null
                || agent.getCard().getId().isBlank()) {
            throw new MultiAgentException("VOICE_INVALID_REQUEST",
                    "agent with a non-blank card id is required");
        }
        if (sessionId == null || sessionId.isBlank()) {
            throw new MultiAgentException("VOICE_INVALID_REQUEST",
                    "sessionId is required");
        }
        if (config == null) {
            throw new MultiAgentException("VOICE_INVALID_REQUEST",
                    "config is required");
        }
        String configJson = buildConfig(config);
        JsonNode root = requireOk(JniVoiceRuntime.nativeCreate(
                agent.getCard().getId(), sessionId, configJson));
        long handle = root.path("handle").asLong(0L);
        if (handle <= 0L) {
            throw new MultiAgentException("VOICE_INVALID_REQUEST",
                    "nativeCreate returned no handle");
        }
        return new DuplexVoiceRuntime(handle);
    }

    /** Install (or clear) the event listener. */
    public synchronized void setListener(Listener listener) {
        ensureOpen();
        JniVoiceRuntime.setListener(handle, listener == null ? null : listener::onEvent);
    }

    /** Start the core voice session (DVM/ASR ports are host-owned no-ops here). */
    public void start() {
        ensureOpen();
        JniVoiceRuntime.nativeStart(handle);
    }

    /** Stop the core voice session and clear the current turn. */
    public void stop() {
        ensureOpen();
        JniVoiceRuntime.nativeStop(handle);
    }

    /** Push one PCM16 frame at 16 kHz mono. */
    public void pushAudio(byte[] pcm16) {
        pushAudio(pcm16, 16_000, 1);
    }

    /** Push one PCM16 frame. */
    public void pushAudio(byte[] pcm16, int sampleRateHz, int channels) {
        ensureOpen();
        if (pcm16 == null || pcm16.length == 0) {
            return;
        }
        JniVoiceRuntime.nativePushAudio(handle, pcm16, sampleRateHz, channels);
    }

    /** ASR detected a new speech segment. */
    public void onAsrSpeechStarted() {
        ensureOpen();
        JniVoiceRuntime.nativeAsrSpeechStarted(handle);
    }

    /**
     * Deliver one ASR final.
     *
     * @param rejectionType {@code reject}, {@code multiturn}, or blank/null.
     */
    public void onAsrFinal(String utteranceId, String text, String rejectionType) {
        ensureOpen();
        JniVoiceRuntime.nativeAsrFinal(handle,
                utteranceId == null ? "" : utteranceId,
                text == null ? "" : text,
                rejectionType == null ? "" : rejectionType);
    }

    /** DVM acoustic state: {@code idle}, {@code listen}, {@code interrupt}, {@code speak}. */
    public void onVoiceState(String state) {
        ensureOpen();
        JniVoiceRuntime.nativeVoiceState(handle, state == null ? "" : state);
    }

    /** Current core state: {@code idle/listening/thinking/speaking}. */
    public String state() {
        ensureOpen();
        JsonNode root = requireOk(JniVoiceRuntime.nativeState(handle));
        return root.path("state").asText("idle");
    }

    @Override
    public synchronized void close() {
        if (closed) {
            return;
        }
        closed = true;
        JniVoiceRuntime.setListener(handle, null);
        try {
            JniVoiceRuntime.nativeStop(handle);
        } finally {
            JniVoiceRuntime.nativeDestroy(handle);
        }
    }

    private void ensureOpen() {
        if (closed) {
            throw new IllegalStateException("DuplexVoiceRuntime is closed");
        }
    }

    private static String buildConfig(Config config) {
        if (isBlank(config.fcEndpoint) || isBlank(config.fcModel)
                || isBlank(config.fcSystemPrompt)) {
            throw new MultiAgentException("VOICE_INVALID_REQUEST",
                    "fcEndpoint, fcModel and fcSystemPrompt are required");
        }
        ObjectNode root = MAPPER.createObjectNode();
        root.put("fcEndpoint", config.fcEndpoint);
        root.put("fcApiKey", config.fcApiKey == null ? "" : config.fcApiKey);
        root.put("fcModel", config.fcModel);
        root.put("fcSystemPrompt", config.fcSystemPrompt);
        if (!isBlank(config.fcToolsJson)) {
            root.put("fcToolsJson", config.fcToolsJson);
        }
        if (!isBlank(config.fcUserTextPrefix)) {
            root.put("fcUserTextPrefix", config.fcUserTextPrefix);
        }
        if (!isBlank(config.fcFinalAnswerPrompt)) {
            root.put("fcFinalAnswerPrompt", config.fcFinalAnswerPrompt);
        }
        root.put("fcTimeoutMs", config.fcTimeoutMs);
        root.put("fcTemperature", config.fcTemperature);
        if (config.fcMaxTokens != null) {
            root.put("fcMaxTokens", config.fcMaxTokens);
        }
        root.put("mergeWindowMs", config.mergeWindowMs);
        root.put("mergeExtendMs", config.mergeExtendMs);
        root.put("maxToolRounds", config.maxToolRounds);
        if (config.maxUtteranceBytes != null) {
            root.put("maxUtteranceBytes", config.maxUtteranceBytes);
        }
        if (!isBlank(config.debugAudioPath)) {
            root.put("debugAudioPath", config.debugAudioPath);
        }
        root.put("includeHistoryInAudio", config.includeHistoryInAudio);
        root.put("fcAnswerAfterTools", config.fcAnswerAfterTools);
        root.put("textFallbackOnAudioReject", config.textFallbackOnAudioReject);
        if (!isBlank(config.toolCallConfigJson)) {
            try {
                root.set("toolCallConfig", MAPPER.readTree(config.toolCallConfigJson));
            } catch (Exception error) {
                throw new MultiAgentException("VOICE_INVALID_REQUEST",
                        "toolCallConfigJson is invalid: " + error.getMessage());
            }
        }
        return root.toString();
    }

    private static boolean isBlank(String value) {
        return value == null || value.isBlank();
    }

    private static JsonNode requireOk(String json) {
        JsonNode root;
        try {
            root = MAPPER.readTree(json);
        } catch (Exception error) {
            throw new IllegalStateException("invalid voice-runtime response: " + json, error);
        }
        if (root == null || !root.path("ok").asBoolean(false)) {
            JsonNode error = root == null ? null : root.path("error");
            String message = error == null ? json : error.path("message").asText(json);
            throw new MultiAgentException("VOICE_RUNTIME_ERROR", message);
        }
        return root;
    }
}
