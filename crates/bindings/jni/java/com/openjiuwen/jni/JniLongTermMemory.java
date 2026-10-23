package com.openjiuwen.jni;

/** Native ownership boundary for independently constructed long-term memory. */
public final class JniLongTermMemory {
    static {
        NativeLibLoader.load();
    }

    private JniLongTermMemory() {}

    public static native String create(String modelClientJson, String modelRequestJson, String memoryJson);

    public static native String search(String memoryId, String query, String userId, String scopeId, int limit);

    /** Releases this Java owner's handle; attached agents retain their own native reference. */
    public static native String destroy(String memoryId);
}
