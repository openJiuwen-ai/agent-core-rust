package com.openjiuwen.jni;

/**
 * 向 Rust 核心注册宿主侧 embedding 回调。
 *
 * <p>注册后，长期记忆可通过 {@code LongTermMemory.Builder#hostEmbedding(String)}
 * 引用同一 {@code providerId}，由本回调完成向量化，无需编入 {@code store-net}
 * 的 HTTP embedding 客户端。注册为进程级；同一 id 不可重复注册，也没有注销。
 *
 * <p>回调在阻塞线程上调用，允许同步访问端侧模型或自行发起 HTTP。
 */
public final class JniEmbeddingProvider {

    /**
     * 宿主 embedding 回调。
     *
     * <p>请求为 JSON：{@code {"texts":["..."],"batch_size":null}}。
     * 成功返回 {@code {"embeddings":[[...],...]}}，失败返回 {@code {"error":"..."}}；
     * {@code null}、空串或非法 JSON 均视为调用失败。向量维度必须与注册时的
     * {@code dimension} 一致。
     */
    public interface HostEmbeddingCall {
        /**
         * @param requestJson 核心生成的 embedding 请求 JSON
         * @return embeddings JSON，或 {@code {"error":"..."}}
         */
        String onEmbed(String requestJson);
    }

    static {
        NativeLibLoader.load();
    }

    private JniEmbeddingProvider() {
    }

    /**
     * 注册宿主 embedding 处理器。
     *
     * @param providerId 路由 id，须与 {@code hostEmbedding(providerId)} 一致
     * @param dimension  向量维度，须为正整数
     * @param callback   阻塞回调
     * @throws IllegalStateException id 已注册、参数非法，或原生注册失败
     */
    public static void register(String providerId, int dimension, HostEmbeddingCall callback) {
        if (!nativeRegister(providerId, dimension, callback)) {
            throw new IllegalStateException(
                    "host embedding provider already registered or rejected: " + providerId);
        }
    }

    private static native boolean nativeRegister(String providerId, int dimension, Object callback);
}
