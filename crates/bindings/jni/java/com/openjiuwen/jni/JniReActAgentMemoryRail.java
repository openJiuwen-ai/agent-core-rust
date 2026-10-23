package com.openjiuwen.jni;

/** JNI boundary for installing the native long-term-memory rail. */
public final class JniReActAgentMemoryRail {
    static {
        NativeLibLoader.load();
    }

    private JniReActAgentMemoryRail() {}

    public static native String attach(
            String agentInstanceId, String attachmentId, String scopeId, String memoryId, String configJson);

    public static native String detach(String agentInstanceId, String attachmentId);

    public static native String waitForMemory(String agentInstanceId);
}
