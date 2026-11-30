package com.openjiuwen.jni;

/** JNI boundary for installing the native long-term-memory rail. */
public final class JniReActAgentMemoryRail {
    static {
        NativeLibLoader.load();
    }

    private JniReActAgentMemoryRail() {}

    public static native String attach(
            String agentInstanceId, String attachmentId, String scopeId, String memoryId, String configJson);

    /**
     * 跨 .so Arc 桥：以 memory AAR 的 engineInfo 快照（借用指针/元数据/构建指纹）
     * 装配记忆 rail。engineInfoJson 由 Java 侧反射取得后原样透传，本侧不解析。
     */
    public static native String attachWithEnginePtr(
            String agentInstanceId, String attachmentId, String scopeId,
            String engineInfoJson, String configJson);

    public static native String detach(String agentInstanceId, String attachmentId);

    public static native String waitForMemory(String agentInstanceId);
}
