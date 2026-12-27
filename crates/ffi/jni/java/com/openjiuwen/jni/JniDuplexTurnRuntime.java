package com.openjiuwen.jni;

/** 单智能体前台轮次。回调在独立的守护线程上按顺序投递。 */
public final class JniDuplexTurnRuntime {
    static {
        NativeLibLoader.load();
    }

    private static final java.util.concurrent.ExecutorService DISPATCH =
            java.util.concurrent.Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = java.util.concurrent.Executors.defaultThreadFactory().newThread(runnable);
                thread.setDaemon(true);
                thread.setUncaughtExceptionHandler((failedThread, failure) ->
                        com.openjiuwen.core.common.logging.Loggers.AGENT.error(
                                "uncaught exception in " + failedThread.getName() + ": " + failure));
                return thread;
            });

    private static volatile JniDuplexTurnListener listener;

    private JniDuplexTurnRuntime() {
    }

    /** First cancel wins; {@code false} when the turn is already terminal. */
    public static native boolean nativeCancelTurn(String turnId);
    public static native String nativeStartAgentTurn(String agentId, String sessionId,
                                                     String messageJson, String turnId);

    private static native void nativeSetListenerEnabled(boolean enabled);

    /** Install (or clear, with {@code null}) the event listener. */
    public static void setListener(JniDuplexTurnListener newListener) {
        listener = newListener;
        nativeSetListenerEnabled(newListener != null);
    }

    public static JniDuplexTurnListener getListener() {
        return listener;
    }

    /** Called by native code for every {@code TURN_*} event. */
    public static void dispatchEvent(String eventJson) {

        JniDuplexTurnListener current = listener;
        if (current != null) {
            DISPATCH.execute(() -> {
                if (listener == current) {
                    current.onEvent(eventJson);
                }
            });
        }
    }
}
