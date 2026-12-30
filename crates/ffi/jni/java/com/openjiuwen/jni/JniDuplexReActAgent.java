package com.openjiuwen.jni;

/** 端侧双工智能体的 JNI 句柄。相同卡片 ID 的不同实例相互隔离。 */
public final class JniDuplexReActAgent implements AutoCloseable {
    static {
        NativeLibLoader.load();
    }

    private final String agentId;
    private volatile boolean closed;

    public JniDuplexReActAgent(String id, String name, String description, String configJson) {
        this.agentId = nativeCreate(id, name, description, configJson);
        if (agentId == null || agentId.isBlank()) {
            throw new IllegalStateException("Could not create duplex agent");
        }
    }

    private native String nativeCreate(String id, String name, String description, String configJson);

    /** 返回此实例的原生句柄，用于绑定轮次和语音回调。 */
    public String handle() {
        if (closed) {
            throw new IllegalStateException("Duplex agent is closed");
        }
        return agentId;
    }

    /** 首次打开会话前绑定合并窗口，单位为毫秒。已绑定的端口沿用原配置。 */
    public void configureWindow(long waitMs, long extendMs) {
        configureWindow(waitMs, extendMs, true);
    }

    /** 首次打开会话前固定窗口及是否发布工具超时进度。 */
    public native void configureWindow(long waitMs, long extendMs, boolean timeoutSettleEnabled);

    /** 提交一次文本调用，返回控制器的 JSON 结果。 */
    public native String invoke(String inputsJson, String conversationId);

    /** 提交文本请求，返回按顺序排列的增量与终帧 JSON 数组。 */
    public native String stream(String inputsJson, String conversationId);

    /** 声明已由宿主按智能体标签注册的工具卡片。 */
    public native String addTool(String toolCardJson);

    /** 取消本实例对应会话的活动输入并释放该会话的历史。 */
    public native void releaseSession(String sessionId);

    private native void destroy();

    @Override
    public synchronized void close() {
        if (!closed) {
            closed = true;
            destroy();
        }
    }
}
