package com.openjiuwen.memory;

/**
 * K-V 召回融合改写器——Rust 规则快链路的纯函数门面（零模型、零状态）。
 *
 * <p>输入为本轮用户 query、变量库召回（{@code searchMemory} 返回的
 * {@code variables} 段，JSON 对象形态）与 K-V 词典 JSON 文本（与引擎
 * 构造配置 {@code fast_path.dictionary} 同一份资产）；输出为融合改写后
 * 的 query——命令型话术按锚点插入偏好定语（“打开氛围灯”+颜色红 →
 * “打开红色的氛围灯”），非命令、无召回或被三铁律拦截时原样返回。</p>
 *
 * <p>容错语义与 demo 侧一致：参数非法或词典解析失败时原样返回原
 * query（不抛异常，融合旁路绝不阻断对话）。词典是核心配置资产，
 * 构造引擎时校验失败仍会 fail-fast，此处仅兜底调用期错误。</p>
 */
public final class KvQueryFuser {
    static {
        System.loadLibrary("jiuwen_memory_jni");
    }

    private KvQueryFuser() {}

    /**
     * 对命令型 query 执行召回融合改写。
     *
     * @param query          本轮用户原话
     * @param variablesJson  变量召回 JSON 对象（key=词典 key，value=库中现值）
     * @param dictionaryJson K-V 词典 JSON 文本（含可选 fusion 覆盖段）
     * @return 融合改写后的 query；未改写或出错时与原 query 相等
     */
    public static native String fuse(String query, String variablesJson, String dictionaryJson);
}
