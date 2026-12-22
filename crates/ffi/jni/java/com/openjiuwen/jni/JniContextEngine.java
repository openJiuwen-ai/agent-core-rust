package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;

import com.openjiuwen.core.common.schema.BridgeMappers;

import java.util.List;
import java.util.Map;
import java.util.LinkedHashMap;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge for Rust {@code ContextEngine} (the context lifecycle surface).
 *
 * <p>The actual behavior (context creation with processor pipeline, context pooling
 * keyed by sessionId_contextId, session-state hydration, context save/restore) lives
 * in Rust at {@code context_engine/engine.rs}. The Java side is a thin delegation
 * shell: it serializes inputs to JSON, calls the native method with a registry handle,
 * and deserializes the returned context handle. No behavioral logic lives in Java
 * (core rule: Rust implements behavior, Java is a thin delegation glue layer).
 *
 * <p>Registry-id model: {@link #nativeCreate(String)} returns a process-unique String
 * id (the Rust side keeps an {@code Arc<ContextEngine>} in a global registry). All
 * subsequent calls take that id. {@link #nativeDispose(String)} drops the entry.
 *
 * <p>Only the production-exercised subset is bridged: ctor (config), {@code createContext}
 * (contextId + session + processors + history + tokenCounter), {@code getContext}
 * (contextId + sessionId), {@code saveContexts}. Unused methods ({@code createContextSimple},
 * {@code createContextWithHistory}, {@code clearContext} variants, {@code registerProcessor},
 * {@code getProcessorClass}) are not bridged — not exercised from app code.
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}. Until wired
 * (step 3c Rust follow-up / 3d), calls raise {@link UnsatisfiedLinkError}.
 */
public final class JniContextEngine {

    /**
     * SNAKE_CASE mapper (shared bridge config): rust {@code ContextEngineConfig}
     * and {@code ProcessorSpec.config} payloads (e.g.
     * {@code MicroCompactProcessorConfig}) deserialize from snake_case wire keys —
     * a camelCase mapper silently fails rust-side parsing and falls back to
     * defaults (no round window, no compact thresholds).
     */
    private static final ObjectMapper MAPPER = BridgeMappers.SNAKE;

    static {
        NativeLibLoader.load();
        com.openjiuwen.core.context.ContextEngine.attachNativeProcessors();
    }

    private JniContextEngine() {
    }

    public static native String nativeCreate(String configJson);

    /** Register a Java {@code ContextProcessor} type with the Rust processor factory. */
    public static native void nativeRegisterJavaProcessor(String processorType);

    public static native void nativeDispose(String handle);

    public static native String nativeCreateContext(String handle, String contextId, String sessionId,
                                                    String processorsJson, String historyJson,
                                                    String tokenCounterJson);

    public static native String nativeGetContext(String handle, String contextId, String sessionId);

    public static native void nativeSaveContexts(String handle, String sessionId, String contextIdsJson);

    // --- ModelContext ops (back JniModelContext's 12 abstract methods).
    // All take the context key returned by nativeCreateContext. ---

    public static native int nativeContextSize(String handle);

    public static native String nativeContextGetMessages(String handle);

    public static native String nativeContextAddMessages(String handle, String messagesJson);

    public static native void nativeContextSetMessages(String handle, String messagesJson);

    public static native String nativeContextPopMessages(String handle, int size, boolean withHistory);

    public static native void nativeContextClearMessages(String handle, boolean withHistory);

    public static native String nativeContextSessionId(String handle);

    public static native String nativeContextContextId(String handle);

    public static native String nativeContextStatistic(String handle);

    public static native String nativeContextGetContextWindow(String handle,
                                                              String systemMessagesJson, String toolsJson,
                                                              String windowSizeJson,
                                                              String dialogueRoundJson,
                                                              String kwargsJson);

    public static native String nativeContextCompress(
            String handle, String processorTypesJson, String kwargsJson);

    // --- Java-friendly wrappers ---

    public static String create(Object config) {
        try {
            String configJson = config != null ? MAPPER.writeValueAsString(config) : "null";
            return nativeCreate(configJson);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniContextEngine.create serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    /** 创建上下文的入参。 */
    public record ContextCreateSpec(String handle, String contextId, String sessionId,
            Object processors, Object history, Object tokenCounter) {
    }

    public static String createContext(ContextCreateSpec spec) {
        String handle = spec.handle();
        String contextId = spec.contextId();
        String sessionId = spec.sessionId();
        Object processors = spec.processors();
        Object history = spec.history();
        Object tokenCounter = spec.tokenCounter();
        try {
            String contextIdValue = contextId != null ? contextId : "null";
            String sessionIdValue = sessionId != null ? sessionId : "null";
            String processorsJson = processors != null ? MAPPER.writeValueAsString(processors) : "null";
            String historyJson = history != null ? MAPPER.writeValueAsString(history) : "null";
            String tokenCounterJson = tokenCounter != null ? MAPPER.writeValueAsString(tokenCounter) : "null";
            return nativeCreateContext(handle, contextIdValue, sessionIdValue, processorsJson,
                    historyJson, tokenCounterJson);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniContextEngine.createContext serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static String getContext(String handle, String contextId, String sessionId) {
        return nativeGetContext(handle,
                contextId != null ? contextId : "null",
                sessionId != null ? sessionId : "null");
    }

    public static void saveContexts(String handle, String sessionId, List<String> contextIds) {
        try {
            String idsJson = contextIds != null ? MAPPER.writeValueAsString(contextIds) : "null";
            nativeSaveContexts(handle, sessionId != null ? sessionId : "null", idsJson);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniContextEngine.saveContexts serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    /**
     * Run the compression-processor pipeline on the context bound to
     * {@code handle}, mirroring Java {@code ModelContext.compressContext(List, Map)}.
     *
     * @param handle         context handle from {@link #createContext}
     * @param processorTypes  processor-type names to filter to (null/empty = all compression processors)
     * @param kwargs          kwargs forwarded to each processor (null = empty)
     * @return {@code "compressed"} or {@code "noop"} (Java's return shape),
     *         wrapped in the standard {@code {code,errMsg,data}} envelope
     */
    public static String compress(String handle, List<String> processorTypes, Map<String, Object> kwargs) {
        try {
            String typesJson = processorTypes != null ? MAPPER.writeValueAsString(processorTypes) : "null";
            String kwargsJson = kwargs != null ? MAPPER.writeValueAsString(kwargs) : "null";
            return nativeContextCompress(handle, typesJson, kwargsJson);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniContextEngine.compress serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    // Suppress unused-import warning for Map (kept for future context-state hydration wrappers).
    @SuppressWarnings("unused")
    private static Map<String, Object> unused() {
        return new LinkedHashMap<>();
    }
}
