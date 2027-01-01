package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.JsonParser;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;
import java.util.function.Supplier;

import static java.util.concurrent.CompletableFuture.completedStage;

/** JVM 端只绑定传输、观察者和工作线程。发送、读取、取消和按代次隔离的客户端均由 Rust 维护。 */
public final class RemoteAgent extends JniSession.Resource {
    private final Executor workers;

    public RemoteAgent(Executor workers) {
        this(RpcTransport.http(), workers, ignored -> {});
    }

    public RemoteAgent(RpcTransport transport, Executor workers, Consumer<String> releaseGroup) {
        super(create(NativeWire.of(transport), Objects.requireNonNull(releaseGroup)));
        this.workers = Objects.requireNonNull(workers);
    }

    private static long create(NativeWire wire, Consumer<String> releaseGroup) {
        return JniSession.create("a2a", (ticket, op, args) -> {
            if ("rpcTrace".equals(op)) return ProtocolAttempt.observe(args);
            releaseGroup.accept(args.get("group").getAsString());
            return completedStage(null);
        }, Map.of("wire", wire.key(), "tracing", ProtocolAttempt.TRACE), wire);
    }

    /** 同步发送 SendMessage。等待 Rust 客户端物理收尾，不占用第二个宿主工作线程。 */
    public RemoteResult invoke(RemoteCall call, RemoteMessage message) {
        return new RemoteResult(request("remoteInvoke", Map.of("call", call, "route", route(message)),
                (ticket, op, args) -> {
                    observe(message, args.get("frame").getAsString());
                    return completedStage(null);
                }, Report.class).join());
    }

    /** 流式返回进度和终态。取消后的停止回执涵盖任务及控制请求。 */
    public Handle stream(RemoteCall call, RemoteMessage message, Consumer<RemoteResult> receiver) {
        Objects.requireNonNull(receiver);
        try {
            // 先保证执行器接收任务，再同步绑定当前客户端。排队期间 release 不会切换旧调用的归属。
            var resolved = CompletableFuture.supplyAsync(() -> route(message), workers);
            return new ProtocolCall(Runnable::run, () -> JniSession.create("remoteStream", (ticket, op, args) -> {
                if ("route".equals(op)) return resolved;
                if ("observe".equals(op)) {
                    observe(message, args.get("frame").getAsString());
                    return completedStage(null);
                }
                var report = JniSession.read(args, "report", Report.class);
                try {
                    receiver.accept(new RemoteResult(report));
                } catch (RuntimeException failure) {
                    // 接收方的 I/O 错误不能作为网络断流证据。
                    return completedStage(new Receipt(report.deliveryId(), "DELIVERY_FAILED", "",
                            report.version(), Optional.empty()));
                }
                return completedStage(new Receipt(report.deliveryId(), "APPLIED", "", report.version(), Optional.empty()));
            }, Map.of("adapter", id(), "call", call), this));
        } catch (RejectedExecutionException rejected) {
            String key = call.operationKey();
            receiver.accept(new RemoteResult(new Report(ReportKind.ATTEMPT_FAILED, key + "/ATTEMPT_FAILED/1", 1,
                    "{}", Optional.empty(), Optional.empty(), Optional.empty(), SendEvidence.NOT_SENT, false, true)));
            return new Handle() {
                @Override public void cancel(String ignored) {}
                @Override public CompletionStage<Receipt> stopped() {
                    return completedStage(new Receipt(key, "STOPPED", "rejected", 0, Optional.empty()));
                }
            };
        }
    }

    Handle execute(Execution request, BoundCall channel, Supplier<RemoteMessage> resolve) {
        // 在转给宿主线程解析前先捕获 Rust 客户端，release 之后的旧响应不能污染同名新会话。
        var current = new AtomicReference<RemoteMessage>();
        return new ProtocolCall(Runnable::run, () -> JniSession.create("a2aAttempt", (ticket, op, args) -> {
            if ("route".equals(op)) {
                return CompletableFuture.supplyAsync(() -> {
                    var message = resolve.get();
                    current.set(message);
                    return route(message);
                }, workers);
            }
            if ("observe".equals(op)) {
                observe(current.get(), args.get("frame").getAsString());
                return completedStage(null);
            }
            return completedStage(channel.report(JniSession.read(args, "report", Report.class)));
        }, Map.of("adapter", id(), "execution", request), this));
    }

    private static void observe(RemoteMessage message, String frame) {
        message.observer().ifPresent(handler -> handler.accept(frame));
    }

    private static Map<String,Object> route(RemoteMessage message) {
        return Map.of("remote", message.remote(), "address", message.address(), "headers", message.headers(),
                "session", JsonParser.parseString(message.sessionJson()), "query", message.query(),
                "metadata", JsonParser.parseString(message.metadataJson()), "instances", message.instances(),
                "minRevision", message.minRevision(), "observe", message.observer().isPresent());
    }

    /** 释放本代客户端，不影响已经归属本代的在途请求。 */
    public void release(Scope scope) {
        sync("releaseScope", scope, Void.class);
    }
}
