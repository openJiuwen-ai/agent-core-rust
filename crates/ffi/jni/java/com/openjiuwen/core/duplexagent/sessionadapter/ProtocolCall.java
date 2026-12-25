package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;
import java.util.concurrent.*;
import java.util.function.LongSupplier;

/** 宿主执行器只负责解析路由；物理操作和取消的最终回执由 Rust 产生。 */
final class ProtocolCall implements Handle {
    private final CompletableFuture<Long> started;
    private final CompletableFuture<Receipt> stopped;

    ProtocolCall(Executor workers, LongSupplier start) {
        started = CompletableFuture.supplyAsync(start::getAsLong, workers);
        stopped = started.thenCompose(key -> JniSession.request(key, "attemptStopped", null, Receipt.class)
                .whenComplete((receipt, error) -> JniSession.discard(key)));
    }

    @Override public void cancel(String reason) {
        started.thenAccept(key -> JniSession.sync(key, "cancelAttempt", reason, Void.class));
    }

    @Override public CompletionStage<Receipt> stopped() { return stopped; }
}
