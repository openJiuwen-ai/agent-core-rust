package com.openjiuwen.jni;

/** 单智能体前台轮次。回调在独立的守护线程上按顺序投递。 */
public final class JniDuplexTurnRuntime implements AutoCloseable {
    static {
        NativeLibLoader.load();
    }

    private static final java.util.concurrent.ConcurrentMap<Long, JniDuplexTurnRuntime> HOSTS =
            new java.util.concurrent.ConcurrentHashMap<>();
    private static final JniDuplexTurnRuntime DEFAULT = new JniDuplexTurnRuntime(0);

    // 不同宿主互不抢占，慢监听器也不会阻塞其他实例。
    private final java.util.concurrent.ExecutorService events =
            java.util.concurrent.Executors.newSingleThreadExecutor(job -> {
                var thread = new Thread(job, "jiuwen-turn-output");
                thread.setDaemon(true);
                return thread;
            });
    private final long id;
    private volatile JniDuplexTurnListener listener;

    private JniDuplexTurnRuntime(long id) {
        this.id = id;
        HOSTS.put(id, this);
    }

    /** 为一次 attach 绑定独立的 turnId 空间和接收端。 */
    public static JniDuplexTurnRuntime attach() { return new JniDuplexTurnRuntime(open()); }

    private static native long open();
    private static native void release(long owner);
    private static native boolean cancel(long owner, String turnId);
    private static native String start(long owner, String agentId, String sessionId, String messageJson, String turnId);

    public String submit(String agentId, String sessionId, String messageJson, String turnId) {
        return start(id, agentId, sessionId, messageJson, turnId);
    }

    public boolean cancel(String turnId) { return cancel(id, turnId); }

    public void setEventSink(JniDuplexTurnListener target) { listener = target; }

    @Override public void close() {
        if (id != 0 && HOSTS.remove(id, this)) {
            listener = null;
            release(id);
            events.shutdown();
        }
    }

    // 静态接口保留默认宿主，复用相同的提交、取消和事件分发。
    public static boolean nativeCancelTurn(String turnId) { return DEFAULT.cancel(turnId); }
    public static String nativeStartAgentTurn(String agentId, String sessionId, String messageJson, String turnId) {
        return DEFAULT.submit(agentId, sessionId, messageJson, turnId);
    }
    public static void setListener(JniDuplexTurnListener listener) { DEFAULT.setEventSink(listener); }
    public static JniDuplexTurnListener getListener() { return DEFAULT.listener; }
    public static void dispatchEvent(String eventJson) { dispatch(0, eventJson); }

    /** 由原生层回调。关闭或替换观察者后丢弃旧队列中尚未交付的事件。 */
    private static void dispatch(long owner, String eventJson) {
        var host = HOSTS.get(owner);
        if (host == null) return;
        var target = host.listener;
        if (target == null) return;
        try {
            host.events.execute(() -> {
                if (host.listener == target) target.onEvent(eventJson);
            });
        } catch (java.util.concurrent.RejectedExecutionException closed) {
            if (!host.events.isShutdown()) throw closed;
        }
    }
}
