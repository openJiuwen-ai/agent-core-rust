package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.JsonObject;
import java.util.List;
import java.util.ServiceLoader;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionStage;

/** Rust 确定协议请求及其发送和接收时机，Java 端保留宿主的日志入口。 */
final class ProtocolAttempt {
    static final boolean TRACE = Boolean.getBoolean("openjiuwen.session.trace");
    private static final List<RpcTransport.Observer> OBSERVERS = TRACE
            ? ServiceLoader.load(RpcTransport.Observer.class, RpcTransport.class.getClassLoader())
                    .stream().map(ServiceLoader.Provider::get).toList()
            : List.of();

    private ProtocolAttempt() {}

    static CompletionStage<Void> observe(JsonObject data) {
        String stage = data.get("stage").getAsString();
        var row = data.getAsJsonObject("event");
        if ("request".equals(stage)) {
            for (var observer : OBSERVERS) {
                observer.beforeExchange(row.get("sessionId").getAsString(), row.get("name").getAsString(),
                        row.get("method").getAsString());
            }
        } else {
            row.addProperty("stage", stage);
            System.getLogger(ProtocolAttempt.class.getName()).log(System.Logger.Level.INFO, "[RPC] " + row);
        }
        return CompletableFuture.completedStage(null);
    }
}
