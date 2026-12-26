package com.openjiuwen.jni;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * JNI bridge for the core voice turn runtime.
 *
 * <p>Turn lifecycle, FC calls, tool execution, reject/accept gating and
 * TTS/DVM callbacks live in Rust
 * ({@code openjiuwen_core::duplexagent::voice::VoiceTurnRuntime}). This class only
 * forwards Java events into native code and dispatches native events back to
 * the installed {@link Listener} on a single daemon thread.
 *
 * <p>Events are JSON objects. {@code type} is one of
 * {@code STATE}, {@code REPLY}, {@code REJECT}, {@code ERROR},
 * {@code TTS_SPEAK}, {@code TTS_STOP}, {@code DVM_FEED_TEXT},
 * {@code DVM_TEXT_END}, {@code INTERRUPT}, {@code TOOL_CALL},
 * {@code TOOL_RESULT}.
 */
public final class JniVoiceRuntime {

    static {
        NativeLibLoader.load();
    }

    private static final ExecutorService DISPATCH =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "voice-runtime-events");
                thread.setDaemon(true);
                return thread;
            });

    private static final ConcurrentMap<Long, Listener> LISTENERS = new ConcurrentHashMap<>();
    private static volatile Listener listener;

    private JniVoiceRuntime() {
    }

    /** Receives async voice-runtime events. */
    @FunctionalInterface
    public interface Listener {
        void onEvent(String eventJson);
    }

    /** Host-side template for a normal tool-call round. */
    @FunctionalInterface
    public interface ToolResultSummarizer {
        String summarize(String resultsJson);
    }

    private static volatile ToolResultSummarizer toolResultSummarizer;

    /** Install (or clear) the tool-result template callback. */
    public static void setToolResultSummarizer(ToolResultSummarizer summarizer) {
        toolResultSummarizer = summarizer;
    }

    /** Called by native code to render the assistant answer for a tool round. */
    public static String dispatchToolResultSummary(String resultsJson) {
        ToolResultSummarizer current = toolResultSummarizer;
        if (current == null) {
            return "";
        }
        try {
            String text = current.summarize(resultsJson);
            return text == null ? "" : text;
        } catch (Throwable failure) {
            System.err.println("[JniVoiceRuntime] summarizer failed: " + failure);
            return "";
        }
    }

    /**
     * Create a native voice runtime.
     *
     * @return {@code {"ok":true,"handle":N}} or an error envelope.
     */
    public static native String nativeCreate(String agentId, String sessionId,
                                             String configJson);

    public static native void nativeStart(long handle);

    public static native void nativeStop(long handle);

    /** Push one PCM16 frame; sample rate/channels are supplied by the host. */
    public static native void nativePushAudio(long handle, byte[] pcm16,
                                              int sampleRateHz, int channels);

    public static native void nativeAsrSpeechStarted(long handle);

    /**
     * Deliver one ASR final.
     *
     * @param rejectionType {@code reject}, {@code multiturn}, or blank/null.
     */
    public static native void nativeAsrFinal(long handle, String utteranceId,
                                             String text, String rejectionType);

    /** DVM acoustic state: {@code idle}, {@code listen}, {@code interrupt}, {@code speak}. */
    public static native void nativeVoiceState(long handle, String state);

    public static native String nativeState(long handle);

    public static native void nativeDestroy(long handle);

    /** Install (or clear) the event listener. One listener per process. */
    public static void setListener(Listener newListener) {
        listener = newListener;
    }

    /** 设置或移除指定实例的监听器，避免同时运行的会话互相接收事件。 */
    public static void setListener(long handle, Listener newListener) {
        if (newListener == null) {
            LISTENERS.remove(handle);
        } else {
            LISTENERS.put(handle, newListener);
        }
    }

    /** 返回进程级备用监听器。 */
    public static Listener getListener() {
        return listener;
    }

    /** Called by native code for every voice-runtime event. */
    public static void dispatchEvent(String eventJson) {
        dispatchEvent(0L, eventJson);
    }

    /** 按创建时的句柄派发。队列中尚未派发的事件不会转交给新监听器。 */
    public static void dispatchEvent(long handle, String eventJson) {
        Listener bound = LISTENERS.get(handle);
        Listener current = bound == null ? listener : bound;
        if (current == null) {
            return;
        }
        DISPATCH.execute(() -> {
            if (LISTENERS.get(handle) != bound || (bound == null && listener != current)) {
                return;
            }
            try {
                current.onEvent(eventJson);
            } catch (Throwable failure) {
                System.err.println("[JniVoiceRuntime] listener failed: " + failure);
            }
        });
    }
}
