package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.core.duplexagent.api.session.SessionApi;
import com.openjiuwen.jni.JniSession;

import java.util.*;
import java.util.function.Consumer;
import static java.util.concurrent.CompletableFuture.completedStage;

/** 发布 Rust 确认的任务事件，终态和查询共用同一份快照。 */
public final class A2aRpcPublisher extends JniSession.Resource {
    A2aRpcPublisher(A2aRpcRequest request, Consumer<String> events) {
        super(JniSession.create("publisher", (ticket, op, args) -> {
            events.accept(args.get("event").getAsString());
            return completedStage(null);
        }, request.key(), request));
    }

    public void announce(String address) { sync("announce", address, Void.class); }

    public void accept(SessionApi.Reply reply, String text, String metadataJson) {
        sync("publish", Map.of("reply", reply, "text", text, "metadata", metadataJson), Void.class);
    }

    public Optional<String> terminal() {
        return Optional.ofNullable(sync("terminal", null, String.class));
    }

    public String completed(String address, String answer) {
        return sync("completed", Map.of("address", address, "answer", answer), String.class);
    }

    public String failure(String reason) { return sync("failure", reason, String.class); }
    public String submissionFailed() { return sync("submissionFailed", null, String.class); }
}
