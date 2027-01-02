package com.openjiuwen.core.duplexagent.sessionloop;

import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

/** 创建由 Rust 拥有调度、提交和取消状态的双工会话。 */
public final class SessionEngine {
    private SessionEngine() {}

    // ANDROID_PROFILE_BEGIN:session
    /** 每次打开新代际时由宿主创建，处理器只能修改归档投影。 */
    public static Session.AsyncContextEngine context(
            LongFunction<CompletionStage<Snapshot>> load,
            BiFunction<RoundInput,String,CompletionStage<List<Message>>> read,
            BiFunction<Write,View,Write> process,
            Function<Write,CompletionStage<Map<String,Receipt>>> persist,
            Function<String,CompletionStage<Map<String,Receipt>>> lookup) {
        return new ContextPorts(load, read, process, persist, lookup);
    }

    /** 在邮箱外先准备整段归档，Rust 校验身份、期限与元数据后才发布及持久化。 */
    public static ArchiveEngine contextWithArchive(
            LongFunction<CompletionStage<Snapshot>> load,
            BiFunction<RoundInput,String,CompletionStage<List<Message>>> read,
            Function<ArchiveRequest,CompletionStage<ArchiveResult>> prepare,
            Function<Write,CompletionStage<Map<String,Receipt>>> persist,
            Function<String,CompletionStage<Map<String,Receipt>>> lookup) {
        return new ContextPorts.Archiving(load, read, prepare, persist, lookup);
    }

    /** 每个 Agent 独占一组端口。调用方应在注销时等待 stop 完成。 */
    public static Agent start(Definition definition, Bindings bindings) {
        Objects.requireNonNull(definition);
        var ports = new SessionPorts(Objects.requireNonNull(bindings));
        return new NativeAgent(JniSession.create("agent", ports, Map.of(
                "definition", definition, "tracing", ports.tracing(),
                "receiptBoundary", bindings.receiptBoundary(), "matchers", bindings.matchers().keySet(),
                "executors", ports.executors(), "metadataKeys", ports.metadataKeys(),
                "replies", bindings.replies().isPresent())));
    }

    // ANDROID_PROFILE_END

    private record Opened(long id, long generation) {}

    // ANDROID_PROFILE_BEGIN:session
    private static final class NativeAgent extends JniSession.Resource implements Agent {
        private final Sessions sessions = new Sessions();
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
            return sessions.keep(request("open", Map.of("scope", scope, "context", initialContext), Opened.class));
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

    // ANDROID_PROFILE_END

    // 同一代际并发打开只能有一个 Java 门面。原生会话关闭时移除本代条目。
    private static class Sessions {
        private final ConcurrentMap<Long,NativeSession> sessions = new ConcurrentHashMap<>();

        final boolean owns(NativeSession session) { return sessions.get(session.generation) == session; }

        final CompletionStage<Session> keep(CompletionStage<Opened> opening) {
            return opening.thenApply(opened -> {
                var session = sessions.computeIfAbsent(opened.generation(), key -> new NativeSession(opened));
                if (session.id != opened.id()) JniSession.discard(opened.id());
                else session.released().whenComplete((r, error) -> sessions.remove(opened.generation(), session));
                return session;
            });
        }
    }

    /** 已装配本地模型和工具的 Agent 复用同一个会话引擎，不加载远程协议端口。 */
    public static final class Local extends Sessions {
        private final String handle;

        public Local(String handle) { this.handle = Objects.requireNonNull(handle); }

        /** 打开本实例作用域内的会话。 */
        public CompletionStage<Session> openSession(Scope scope, Map<String,String> context) {
            return keep(JniSession.request(0, "open", Map.of("local", handle, "scope", scope,
                    "context", context), Opened.class));
        }

        /** 只接受这个 Agent 打开的会话，避免同名会话串用工具或音频。 */
        public Invocation bind(Session session, String turn, String message, byte[] pcm,
                               String config, Function<String,String> observer) {
            return bind(session, turn, message, pcm, config, observer, null);
        }

        /** 为本次语音注册正式轮拒识器。文本没有此端口。 */
        public Invocation bind(Session session, String turn, String message, byte[] pcm,
                               String config, Function<String,String> observer, Matcher rejector) {
            if (!(session instanceof NativeSession target) || !owns(target)) {
                throw new IllegalArgumentException("Expected a session opened by this agent");
            }
            return target.bind(turn, message, pcm, config, observer, rejector);
        }
    }

    /** 本地输入的端点。拒识、异常、取消或回执完成后均应关闭。 */
    public static final class Invocation implements AutoCloseable {
        private final long session;
        private final Input input;

        private Invocation(long session, Input input) {
            this.session = session;
            this.input = input;
        }

        /** 正式提交和判定复用同一份输入。 */
        public Input input() { return input; }

        /** 仅供显式调用 evaluate 的兼容入口使用，正式语音轮直接提交。 */
        public boolean accept(Answer answer) {
            return !"__VOICE_REJECT__".equals(answer.text()) && !(answer.silent() && answer.calls().isEmpty());
        }

        /** 取消尚未提交的绑定，已提交的输入由会话管理。 */
        @Override public void close() {
            JniSession.sync(session, "unbind", input.inputId(), Void.class);
        }
    }

    private static final class NativeSession implements ObservedSession {
        private final long id;
        private final long generation;
        private final CompletableFuture<Receipt> released;

        NativeSession(Opened opened) {
            id = opened.id();
            generation = opened.generation();
            released = JniSession.request(id, "released", null, Receipt.class);
            released.whenComplete((r, error) -> closeHandle());
        }

        private synchronized void closeHandle() {
            // 与 submit、cancel 和 release 的 JNI 入口互斥，已入队的请求由 Rust 持有。
            JniSession.discard(id);
        }

        synchronized Invocation bind(String turn, String message, byte[] pcm,
                                     String config, Function<String,String> observer, Matcher rejector) {
            if (released.isDone()) throw new IllegalStateException("session closed");
            return new Invocation(id, JniSession.bind(id, turn, message, pcm, config, observer, rejector));
        }

        @Override public synchronized CompletionStage<Answer> evaluate(Input input) {
            if (released.isDone()) throw new IllegalStateException("session closed");
            return JniSession.evaluate(id, input);
        }

        @Override public RequestReceipt submit(Input input) {
            return submitTo(input, 0, "", null);
        }

        synchronized RequestReceipt submitTo(Input input, long ingress, String link, Consumer<Reply> receiver) {
            if (released.isDone()) {
                var rejected = released.thenApply(r -> new Receipt(input.inputId(), "REJECTED",
                        "closed", r.version(), Optional.empty()));
                return new RequestReceipt(input.inputId(), rejected, rejected);
            }
            return JniSession.submit(id, input, ingress, link, receiver);
        }

        @Override public synchronized CompletionStage<Receipt> cancel(Target target, String reason) {
            if (released.isDone()) return released.thenApply(r ->
                    new Receipt(target.id(), "REJECTED", "closed", r.version(), Optional.empty()));
            return JniSession.request(id, "cancel", Map.of("target", target, "reason", reason), Receipt.class);
        }

        @Override public synchronized CompletionStage<Receipt> release(String reason) {
            return released.isDone() ? released() : JniSession.request(id, "release", reason, Receipt.class);
        }

        @Override public CompletionStage<Receipt> released() { return released.thenApply(value -> value); }
    }

    // ANDROID_PROFILE_BEGIN:session
    /** 供 A2A 入站端口使用，提交和绑定在同一个 Rust 调用内完成。 */
    public static RequestReceipt submitIngress(Session session, Input input, long ingress,
                                               String link, Consumer<Reply> receiver) {
        if (!(session instanceof NativeSession nativeSession)) throw new IllegalArgumentException("foreign session");
        return nativeSession.submitTo(input, ingress, link, receiver);
    }
    // ANDROID_PROFILE_END
}
