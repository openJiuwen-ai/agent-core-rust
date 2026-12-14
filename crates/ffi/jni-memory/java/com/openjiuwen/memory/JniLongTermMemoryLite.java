package com.openjiuwen.memory;

/** lite 长期记忆对象与原生资源之间的所有权边界（0.2.0 起 AAR 的唯一引擎面）。 */
public final class JniLongTermMemoryLite {
    static {
        System.loadLibrary("jiuwen_memory_jni");
    }

    private JniLongTermMemoryLite() {}

    /** 宿主接管存储模式：以调用方适配器与选项创建 lite 引擎句柄。 */
    public static native String createWithStorage(String optionsJson, MemoryStorageAdapter adapter);

    /** 使用 snake_case JSON 请求执行一项 lite 记忆操作（write/recall/update/delete）。 */
    public static native String operate(String memoryId, String requestJson);

    /** 释放当前 Java 对象持有的句柄；已绑定的 Agent 仍保留各自的原生引用。 */
    public static native String destroy(String memoryId);

}
