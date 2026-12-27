package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.jni.JniSession;
import java.util.Map;

/** JSON-RPC 请求和任务快照共用当前入站端口。 */
public final class A2aRpcHandler extends JniSession.Resource {
    public A2aRpcHandler(A2aIngressAdapter ingress) {
        super(JniSession.create("rpcHandler", null, ingress.key(), ingress));
    }

    public void clear() { sync("clearTasks", null, Void.class); }

    public A2aRpcRequest parse(String body, Map<String,String> headers) {
        long start = System.nanoTime();
        var response = request("parse", Map.of("body", body, "headers", headers), A2aRpcRequest.Parsed.class);
        // 消息和任务快照已在 JNI 入口解析完毕。取消回执可能仍在等待会话邮箱，交给控制响应订阅者。
        var parsed = response.getNow(null);
        if (parsed == null) return new A2aRpcRequest(response.thenApply(A2aRpcRequest.Parsed::control));
        return new A2aRpcRequest(parsed, start);
    }
}
