package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.schema.Event;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge for Rust {@code EventQueue} (controller event dispatch).
 *
 * <p>The actual subscribe/unsubscribe/publish behavior lives in Rust at
 * {@code controller/modules/event_queue.rs}. The Java side is a thin delegation
 * shell: it serializes {@link Event} to JSON, calls the native method with a
 * registry handle, and the Rust side dispatches synchronously to the registered
 * event handler (which itself is a {@code JniEventHandler} bridged upward into Java).
 * No behavioral logic lives in Java (core rule).
 *
 * <p>Registry-id model: {@link #nativeCreate(String)} returns a process-unique
 * String id; all calls take it; {@link #nativeDispose(String)} drops the entry.
 *
 * <p>Only the production-exercised subset is bridged:
 * {@code subscribe}, {@code unsubscribe}, {@code publishEvent},
 * {@code setEventHandler}. {@code buildTopic} is pure string concatenation and
 * stays in Java (formatting, not behavior). {@code start}/{@code stop}/
 * {@code unsubscribeAll}/{@code getConfig}/{@code setConfig} are not bridged
 * (lifecycle driven by the Controller; not called on the base EventQueue from
 * app production code).
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}. Until wired
 * (step 3c Rust follow-up), calls raise {@link UnsatisfiedLinkError}.
 */
public final class JniEventQueue {

    // SNAKE_CASE so the Java camelCase ControllerConfig fields (maxConcurrentTasks,
    // scheduleInterval, ...) align with Rust's snake_case serde fields across the
    // JSON boundary (same convention as JniTaskManager).
    private static final ObjectMapper MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(
                    com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE);

    static {
        NativeLibLoader.load();
    }

    private JniEventQueue() {
    }

    /** Create a Rust {@code EventQueue} from a {@link ControllerConfig} JSON. */
    public static native String nativeCreate(String configJson);

    public static native void nativeDispose(String handle);

    /**
     * Install a Java {@code EventHandler} as the Rust queue's dispatcher target.
     * The handler is wrapped by {@code JniEventHandler} so Rust can call back
     * {@code handleInput}/{@code handleTaskInteraction}/{@code handleTaskCompletion}/
     * {@code handleTaskFailed} upward into Java.
     *
     * @param handle       queue handle
     * @param handlerJson  JSON describing the Java handler (or a handle id for an
     *                      already-registered {@code JniEventHandler})
     */
    public static native void nativeSetEventHandler(String handle, String handlerJson);

    public static native void nativeSubscribe(String handle, String agentId, String sessionId);

    public static native void nativeUnsubscribe(String handle, String agentId, String sessionId);

    public static native void nativePublishEvent(String handle, String agentId,
                                                 String sessionId, String eventJson);

    // --- Java-friendly wrappers ---

    public static String create(ControllerConfig config) {
        try {
            return nativeCreate(MAPPER.writeValueAsString(config));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniEventQueue.create serialize config failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void publishEvent(String handle, String agentId, String sessionId, Event event) {
        try {
            nativePublishEvent(handle, agentId, sessionId, MAPPER.writeValueAsString(event));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniEventQueue.publishEvent serialize event failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }
}
