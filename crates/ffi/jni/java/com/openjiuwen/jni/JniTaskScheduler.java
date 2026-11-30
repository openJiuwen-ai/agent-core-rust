package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.controller.ControllerConfig;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge for Rust {@code TaskScheduler} (the async task scheduling surface).
 *
 * <p>The actual behavior (scheduled executor lifecycle, running-task tracking, pause/cancel
 * with thread interruption, task-thread bookkeeping) lives in Rust. The Java side is a thin
 * delegation shell: it calls the native method with a registry handle. No behavioral logic
 * lives in Java (core rule: Rust implements behavior, Java is a thin delegation glue layer).
 *
 * <p>Registry-id model: {@link #nativeCreate(String)} returns a process-unique String id
 * (the Rust side keeps an {@code Arc} in a global registry). All subsequent calls take
 * that id. {@link #nativeDispose(String)} drops the entry.
 *
 * <p>Only the production-exercised subset is bridged: ctor (config + taskManager +
 * contextEngine + abilityManager + eventQueue + card), {@code start}, {@code stop},
 * {@code pauseTask}, {@code cancelTask}. The Cockpit subclass
 * ({@code CockpitTaskScheduler}) overrides all of these and is the production entry.
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}. Until wired
 * (step 3d), calls raise {@link UnsatisfiedLinkError}.
 */
public final class JniTaskScheduler {

    // SNAKE_CASE so the Java camelCase ControllerConfig fields align with Rust's
    // snake_case serde fields across the JSON boundary.
    private static final ObjectMapper MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(
                    com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE);

    static {
        NativeLibLoader.load();
    }

    private JniTaskScheduler() {
    }

    public static native String nativeCreate(String configJson);

    public static native void nativeDispose(String handle);

    public static native void nativeStart(String handle);

    public static native void nativeStop(String handle);

    public static native boolean nativePauseTask(String handle, String taskId);

    public static native boolean nativeCancelTask(String handle, String taskId);

    public static String create(ControllerConfig config) {
        try {
            return nativeCreate(config != null
                    ? MAPPER.writeValueAsString(config) : "{}");
        } catch (JsonProcessingException e) {
            return nativeCreate("{}");
        }
    }
}
