package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.jni.JniSession;

import java.util.Objects;
import java.util.concurrent.*;
import java.util.function.Consumer;

/** 一次入站请求，包含控制响应或可提交的消息。 */
public final class A2aRpcRequest extends JniSession.Resource {
    record Parsed(long id, A2aRpcSend send, String control) {}
    private final A2aRpcSend send;
    private final CompletionStage<String> control;

    A2aRpcRequest(CompletionStage<String> control) {
        super(0);
        this.control = control;
        this.send = null;
    }

    A2aRpcRequest(Parsed data, long start) {
        super(data.id());
        var value = data.send();
        // Rust Instant 与 System.nanoTime 不共享起点，跨边界只传剩余时长。
        send = value == null ? null : new A2aRpcSend(value.contextId(), value.messageId(), value.link(),
                value.metadataJson(), value.query(), value.minimum(), start + value.deadline(), value.stream());
        control = data.control() == null ? null : CompletableFuture.completedStage(data.control());
    }

    long key() { return id(); }

    public CompletionStage<String> control() { return control; }
    public A2aRpcSend send() { return send; }

    public A2aRpcPublisher publisher(Consumer<String> events) {
        Objects.requireNonNull(send);
        return new A2aRpcPublisher(this, events);
    }
}
