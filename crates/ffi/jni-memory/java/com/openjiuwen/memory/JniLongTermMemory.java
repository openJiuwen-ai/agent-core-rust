package com.openjiuwen.memory;

/** 独立创建的长期记忆对象与原生资源之间的所有权边界。 */
public final class JniLongTermMemory {
    static {
        System.loadLibrary("jiuwen_memory_jni");
    }

    private JniLongTermMemory() {}

    /** 根据模型和后端 JSON 配置创建长期记忆句柄。 */
    public static native String create(String modelClientJson, String modelRequestJson, String memoryJson);

    /** 宿主接管存储模式：以调用方适配器与选项创建长期记忆句柄。 */
    public static native String createWithStorage(String modelClientJson, String modelRequestJson,
            String optionsJson, MemoryStorageAdapter adapter);

    /** 查询指定用户与 scope 的记忆、变量及总数。 */
    public static native String search(String memoryId, String query, String userId, String scopeId, int limit);

    /** 使用 snake_case JSON 请求执行一项公开的长期记忆操作。 */
    public static native String operate(String memoryId, String requestJson);

    /** 释放当前 Java 对象持有的句柄；已绑定的 Agent 仍保留各自的原生引用。 */
    public static native String destroy(String memoryId);

    /** 跨 .so Arc 桥：返回借用指针、vector 开关与构建指纹的原子快照（JSON）。 */
    public static native String engineInfo(String memoryId);
}
