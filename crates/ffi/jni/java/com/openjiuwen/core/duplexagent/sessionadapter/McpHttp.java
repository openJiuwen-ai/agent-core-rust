package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.core.foundation.tool.mcp.client.McpHttpWire;
import java.util.function.*;

/** 注入 MCP HTTP 引擎。流式分片在 Rust 中按 SSE 或 JSON 还原。 */
public final class McpHttp {
    private McpHttp() {}

    public static <R> RpcTransport bind(Function<McpHttpWire.Request,R> adapt, Function<R,RpcHttpResponse> execute,
                                         BiFunction<R,RpcCallbacks,Runnable> open) {
        return NativeWire.bind("mcpHttp", McpHttpWire.Request.class, adapt, execute, open);
    }

    public static RpcTransport bind(McpHttpWire engine) {
        return bind(Function.identity(), request -> {
            var response = engine.execute(request);
            return new RpcHttpResponse(response.status(), response.headers(), response.body());
        }, (request, callbacks) -> engine.executeStream(request, request.timeout(), callbacks.data(), error -> {
            if (error instanceof McpHttpWire.StreamException http) callbacks.failure(http.status(), http);
            else callbacks.error().accept(error);
        }, callbacks.complete())::cancel);
    }
}
