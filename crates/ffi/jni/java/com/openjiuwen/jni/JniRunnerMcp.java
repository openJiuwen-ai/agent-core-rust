package com.openjiuwen.jni;

/**
 * 标准 L1/L2/Full 的 MCP 工具装配桥接。设备档不包含此类。
 *
 * <p>与基础 JniRunner 分离，确保 L0 加载基础 Runner 时不会要求注册 MCP 方法。
 */
public final class JniRunnerMcp {
    static {
        NativeLibLoader.load();
    }

    private JniRunnerMcp() {
    }

    /**
     * 将已连接 MCP 客户端发现的工具注册到 Rust ResourceMgr。
     *
     * @param clientHandle JniMcpClient 持有的原生客户端句柄
     * @param toolsJson 使用 snake_case 字段名的工具卡片 JSON 数组
     * @param tag 资源所属标记，空字符串表示无标记
     * @return 注册结果或错误的 JSON 表示
     */
    public static native String nativeRegisterMcpTools(long clientHandle, String toolsJson, String tag);
}
