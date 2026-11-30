package com.openjiuwen.memory;

/**
 * 向 Rust 核心注册宿主模型客户端回调（memory 专属 AAR）。
 *
 * <p>注册后，长期记忆的抽取模型可在模型客户端 JSON 中使用
 * {@code "client_provider":"Custom"} + {@code "client_id"} 匹配注册 id，
 * 由本回调完成推理（端侧 MNN、自管服务等），替代 HTTP 模型调用。
 * 注册为进程级；同一 id 不可重复注册，也没有注销。</p>
 *
 * <p>本类注册到 {@code libjiuwen_memory_jni.so} 的原生注册表，与主线 AAR 的
 * {@code com.openjiuwen.jni.JniModelProvider} 互不可见：双 AAR 并存的 App
 * 须按引擎所在 AAR 分别注册，client id 可复用。</p>
 *
 * <p>回调在阻塞线程上调用，允许同步阻塞数秒（例如端侧模型推理）。
 * 须在创建 {@link LongTermMemory} 之前完成注册——原生侧在创建期即按
 * client id 解析回调。</p>
 */
public final class JniModelProvider {

    /**
     * 宿主模型回调。
     *
     * <p>请求为 {@code CustomModelRequest} JSON（含 {@code call_id}、
     * {@code model}、{@code messages}、{@code tools}、{@code config}、
     * {@code stream}、{@code timeout_ms}）。成功返回 {@code AssistantMessage}
     * JSON，失败返回 {@code {"error":"..."}}；{@code null}、空串或非法 JSON
     * 均视为调用失败。</p>
     */
    public interface HostModelCall {
        /**
         * @param requestJson 核心生成的模型请求 JSON
         * @return AssistantMessage JSON，或 {@code {"error":"..."}}
         */
        String onModelCall(String requestJson);
    }

    static {
        System.loadLibrary("jiuwen_memory_jni");
    }

    private JniModelProvider() {
    }

    /**
     * 注册宿主模型处理器。
     *
     * @param clientId 路由 id，须与模型客户端 JSON 的 {@code client_id} 一致
     * @param callback 阻塞回调
     * @throws IllegalStateException id 已注册、参数非法，或原生注册失败
     */
    public static void register(String clientId, HostModelCall callback) {
        if (!nativeRegister(clientId, callback)) {
            throw new IllegalStateException(
                    "custom model handler already registered or rejected: " + clientId);
        }
    }

    private static native boolean nativeRegister(String clientId, Object callback);
}
