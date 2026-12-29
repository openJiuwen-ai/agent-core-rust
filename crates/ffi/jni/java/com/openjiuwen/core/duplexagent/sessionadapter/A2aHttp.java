package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.jni.JniSession;
import java.util.function.*;
import static java.util.concurrent.CompletableFuture.completedStage;

/** 注入返回完整 SSE 事件的 A2A 引擎。 */
public final class A2aHttp {
    static final String AFFINITY = "x-jiuwen-a2a-affinity-key";
    private A2aHttp() {}

    public static <R> RpcTransport bind(Function<A2aHttpRequest,R> adapt, Function<R,RpcHttpResponse> execute,
                                         BiFunction<R,RpcCallbacks,Runnable> open) {
        return NativeWire.bind("a2aHttp", A2aHttpRequest.class, adapt, execute, open);
    }

    public static Consumer<String> releaseWhenIdle(Predicate<String> release) {
        return group -> JniSession.request(0, "releaseIdle", group, (ticket, op, args) ->
                completedStage(release.test(args.get("group").getAsString())), Void.class);
    }
}
