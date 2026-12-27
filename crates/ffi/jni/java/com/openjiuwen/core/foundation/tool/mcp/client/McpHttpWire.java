/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.client;

import java.time.Duration;
import java.util.Map;
import java.util.function.Consumer;

/**
 * MCP 出站调用的宿主 HTTP 接口。只使用 JDK 类型，便于宿主接入已有传输。
 * AgentCommonSDK 在注册时把 {@code McpHttpEngineHook} 绑定到此接口。
 * 流式 POST 可能返回 SSE 或 JSON，响应头不一定可用，因此 {@link #executeStream} 直接传递原始分块。
 */
public interface McpHttpWire {

    /** 同步 HTTP 请求。创建会话时需要读取响应头。 */
    Response execute(Request request);

    /**
     * 每次 {@code onChunk} 收到一个传输分块，可能只包含部分 SSE 帧。
     * {@code onError} 与 {@code onComplete} 互斥，且只触发一次。
     */
    Cancellable executeStream(
            Request request,
            Duration idleTimeout,
            Consumer<String> onChunk,
            Consumer<Throwable> onError,
            Runnable onComplete);

    interface Cancellable {
        void cancel();
    }

    /**
     * @param method HTTP 方法
     * @param url 绝对 URL
     * @param headers 请求头
     * @param body 可选请求正文
     * @param contentType 可选的 Content-Type
     * @param timeout 可选的同步请求超时提示
     * @param insecureTls 为真时，支持该选项的引擎会跳过证书校验
     */
    record Request(
            String method,
            String url,
            Map<String, String> headers,
            String body,
            String contentType,
            Duration timeout,
            boolean insecureTls) {
    }

    record Response(int status, Map<String, String> headers, String body) {
    }

    /** 流式请求失败，可携带 HTTP 状态码，例如会话丢失时的 404。 */
    final class StreamException extends RuntimeException {
        private final int status;

        public StreamException(String message, int status) {
            super(message);
            this.status = status;
        }

        public StreamException(String message, int status, Throwable cause) {
            super(message, cause);
            this.status = status;
        }

        public int status() {
            return status;
        }
    }
}
