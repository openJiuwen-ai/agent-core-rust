package com.openjiuwen.core.duplexagent.sessionloop;

import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

/** 创建由 Rust 拥有调度、提交和取消状态的双工会话。 */
public final class SessionEngine {
    private SessionEngine() {}

    /** 每次打开新代际时由宿主创建，处理器只能修改归档投影。 */
    public static Session.AsyncContextEngine context(
            LongFunction<CompletionStage<Snapshot>> load,
            BiFunction<RoundInput,String,CompletionStage<List<Message>>> read,
            BiFunction<Write,View,Write> process,
            Function<Write,CompletionStage<Map<String,Receipt>>> persist,
            Function<String,CompletionStage<Map<String,Receipt>>> lookup) {
        return new ContextPorts(load, read, process, persist, lookup);
    }

    /** 每个 Agent 独占一组端口。调用方应在注销时等待 stop 完成。 */
    public static Agent start(Definition definition, Bindings bindings) {
        Objects.requireNonNull(definition);
        var ports = new SessionPorts(Objects.requireNonNull(bindings));
        return new NativeAgent(JniSession.create("agent", ports, Map.of(
                "definition", definition, "tracing", ports.tracing(),
                "receiptBoundary", bindings.receiptBoundary(), "matchers", bindings.matchers().keySet(),
                "executors", bindings.executors().keySet(), "replies", bindings.replies().isPresent())));
    }

    private record Opened(long id, long generation) {}

    private static final class NativeAgent extends JniSession.Resource implements Agent {
        private final ConcurrentMap<Long,NativeSession> sessions = new ConcurrentHashMap<>();
        private CompletableFuture<Receipt> stopped;
        private long version = 1;

        NativeAgent(long id) { super(id); }

        @Override public synchronized CompletionStage<Receipt> reloadDefinition(Definition next) {
            if (stopped != null) {
                return CompletableFuture.completedStage(
                        new Receipt(next.agentId(), "REJECTED", "scope", version, Optional.empty()));
            }
            // 配置发布是同步决策。按调用顺序更新版本，停止后仍可返回最后一个已发布的版本。
            var result = sync("reload", next, Receipt.class);
            version = result.version();
            return CompletableFuture.completedStage(result);
        }

        @Override public synchronized CompletionStage<Receipt> refreshCapabilities(String tenantId, String source) {
            if (stopped != null) {
                return CompletableFuture.completedStage(
                        new Receipt(source, "FAILED", "stopped", 0, Optional.empty()));
            }
            return request("refresh", Map.of("tenant", tenantId, "source", source), Receipt.class);
        }

        @Override public synchronized CompletionStage<Session> openSession(Scope scope, Map<String,String> initialContext) {
            if (stopped != null) return CompletableFuture.failedStage(new IllegalStateException("scope unavailable"));
            return request("open", Map.of("scope", scope, "context", initialContext), Opened.class)
                    .thenApply(opened -> {
                        // SDK 通过对象身份识别重连。同一代际即便并发打开，也只能有一个 Java 门面。
                        var session = sessions.computeIfAbsent(opened.generation(), key -> new NativeSession(opened.id()));
                        if (session.nativeId() != opened.id()) JniSession.discard(opened.id());
                        else session.released().whenComplete((r, error) -> sessions.remove(opened.generation(), session));
                        return session;
                    });
        }

        @Override public synchronized CompletionStage<Receipt> stop(String mode) {
            boolean valid = "CANCEL".equals(mode) || "DRAIN".equals(mode);
            if (stopped == null) {
                var result = request("stop", Objects.requireNonNull(mode), Receipt.class);
                if (!valid) return result;
                stopped = result;
                stopped.whenComplete((r, error) -> drop());
            }
            return valid ? stopped.copy()
                    : stopped.thenApply(r -> new Receipt(r.id(), "REJECTED", "mode", 0, Optional.empty()));
        }
    }

    private static final class NativeSession extends JniSession.Resource implements Session {
        private final CompletableFuture<Receipt> released;

        NativeSession(long id) {
            super(id);
            released = request("released", null, Receipt.class);
            released.whenComplete((r, error) -> closeHandle());
        }

        private synchronized void closeHandle() {
            // 与 submit、cancel 和 release 的 JNI 入口互斥，已入队的请求由 Rust 持有。
            drop();
        }

        long nativeId() { return id(); }

        @Override public RequestReceipt submit(Input input) {
            return submitTo(input, 0, "", null);
        }

        synchronized RequestReceipt submitTo(Input input, long ingress, String link, Consumer<Reply> receiver) {
            if (released.isDone()) {
                var rejected = released.thenApply(r -> new Receipt(input.inputId(), "REJECTED",
                        "closed", r.version(), Optional.empty()));
                return new RequestReceipt(input.inputId(), rejected, rejected);
            }
            return JniSession.submit(id(), input, ingress, link, receiver);
        }

        @Override public synchronized CompletionStage<Receipt> cancel(Target target, String reason) {
            if (released.isDone()) return released.thenApply(r ->
                    new Receipt(target.id(), "REJECTED", "closed", r.version(), Optional.empty()));
            return request("cancel", Map.of("target", target, "reason", reason), Receipt.class);
        }

        @Override public synchronized CompletionStage<Receipt> release(String reason) {
            return released.isDone() ? released.copy() : request("release", reason, Receipt.class);
        }

        @Override public CompletionStage<Receipt> released() { return released.copy(); }
    }

    /** 供 A2A 入站端口使用，提交和绑定在同一个 Rust 调用内完成。 */
    public static RequestReceipt submitIngress(Session session, Input input, long ingress,
                                               String link, Consumer<Reply> receiver) {
        if (!(session instanceof NativeSession nativeSession)) throw new IllegalArgumentException("foreign session");
        return nativeSession.submitTo(input, ingress, link, receiver);
    }
}
