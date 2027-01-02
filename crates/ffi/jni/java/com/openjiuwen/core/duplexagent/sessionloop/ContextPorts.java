package com.openjiuwen.core.duplexagent.sessionloop;

import com.google.gson.JsonObject;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.*;

import static com.openjiuwen.jni.JniSession.read;
import static java.util.concurrent.CompletableFuture.completedStage;

/** 每一代上下文绑定一组存储回调。会话内的归档顺序、超时和修复均由 Rust 决定。 */
class ContextPorts implements Session.AsyncContextEngine {
    private final LongFunction<CompletionStage<Snapshot>> load;
    private final BiFunction<RoundInput,String,CompletionStage<List<Message>>> readWindow;
    private final BiFunction<Write,View,Write> process;
    private final Function<Write,CompletionStage<Map<String,Receipt>>> persist;
    private final Function<String,CompletionStage<Map<String,Receipt>>> lookup;
    private final AtomicBoolean bound = new AtomicBoolean();
    private volatile boolean closed;
    private volatile Snapshot snapshot;

    ContextPorts(LongFunction<CompletionStage<Snapshot>> load,
                 BiFunction<RoundInput,String,CompletionStage<List<Message>>> readWindow,
                 BiFunction<Write,View,Write> process,
                 Function<Write,CompletionStage<Map<String,Receipt>>> persist,
                 Function<String,CompletionStage<Map<String,Receipt>>> lookup) {
        this.load = Objects.requireNonNull(load);
        this.readWindow = Objects.requireNonNull(readWindow);
        this.process = Objects.requireNonNull(process);
        this.persist = Objects.requireNonNull(persist);
        this.lookup = Objects.requireNonNull(lookup);
    }

    @Override public CompletionStage<Snapshot> load(long minimum) {
        return load.apply(minimum).thenApply(value -> {
            if (closed) throw new CancellationException("closed generation");
            if (!bound.get()) snapshot = Objects.requireNonNull(value);
            return value;
        });
    }

    @Override public CompletionStage<List<Message>> getContextWindow(RoundInput input, String use) {
        if (closed || (!bound.get() && (snapshot == null || input.view().revision() != snapshot.revision())))
            throw new CancellationException("stale window");
        if (!MODEL.equals(use) && !MATCHER.equals(use)) throw new IllegalArgumentException("window use");
        return readWindow.apply(input, use).thenApply(List::copyOf);
    }

    private record Appended(Snapshot snapshot, Write write) {}

    @Override public synchronized Snapshot addMessages(Write accepted, View origin, BooleanSupplier repairAllowed,
                                                         Consumer<Map<String,Receipt>> persisted) {
        if (bound.get() || snapshot == null || closed) throw new IllegalStateException("unavailable context");
        List<Message> edits;
        try {
            edits = process.apply(accepted, origin).segment();
        } catch (RuntimeException invalid) {
            edits = accepted.segment();
        }
        var result = JniSession.sync(0, "append",
                Map.of("snapshot", snapshot, "write", accepted, "edits", edits), Appended.class);
        snapshot = result.snapshot();
        persist.apply(result.write()).exceptionallyCompose(error -> !closed && repairAllowed.getAsBoolean()
                ? lookup.apply(accepted.commitId()) : CompletableFuture.failedStage(error)).thenAccept(persisted);
        return snapshot;
    }

    @Override public CompletionStage<Void> close() {
        closed = true;
        return completedStage(null);
    }

    static final class Archiving extends ContextPorts implements ArchiveEngine {
        private final Function<ArchiveRequest,CompletionStage<ArchiveResult>> prepare;

        Archiving(LongFunction<CompletionStage<Snapshot>> load,
                  BiFunction<RoundInput,String,CompletionStage<List<Message>>> read,
                  Function<ArchiveRequest,CompletionStage<ArchiveResult>> prepare,
                  Function<Write,CompletionStage<Map<String,Receipt>>> persist,
                  Function<String,CompletionStage<Map<String,Receipt>>> lookup) {
            super(load, read, (write, origin) -> write, persist, lookup);
            this.prepare = Objects.requireNonNull(prepare);
        }

        @Override public CompletionStage<ArchiveResult> prepareArchive(ArchiveRequest request) {
            if (!request.live().getAsBoolean()) throw new CancellationException("stale archive");
            return prepare.apply(request);
        }

        @Override public Snapshot addMessages(Write write, View origin, BooleanSupplier repair,
                                                Consumer<Map<String,Receipt>> persisted) {
            throw new IllegalStateException("archive approval required");
        }

        @Override public Snapshot publishPrepared(Write approved, View origin, BooleanSupplier repair,
                                                   Consumer<Map<String,Receipt>> persisted) {
            return super.addMessages(approved, origin, repair, persisted);
        }
    }

    private record Loaded(Snapshot snapshot, boolean archive, boolean custom) {}

    /** 自定义引擎在 addMessages 内自行发起持久化，回执须沿用同一个提交编号。 */
    static final class Binding {
        private final Session.AsyncContextEngine context;
        private final ConcurrentMap<String,CompletableFuture<Map<String,Receipt>>> pending = new ConcurrentHashMap<>();
        private volatile boolean closed;

        Binding(Session.AsyncContextEngine context) {
            this.context = Objects.requireNonNull(context);
            if (context instanceof ContextPorts ports && !ports.bound.compareAndSet(false, true))
                throw new IllegalStateException("shared context engine");
        }

        CompletionStage<?> load(long minimum) {
            return context.load(minimum).thenApply(snapshot ->
                    new Loaded(snapshot, context instanceof ArchiveEngine, !(context instanceof ContextPorts)));
        }

        CompletionStage<?> call(String op, JsonObject data, BooleanSupplier live) {
            return switch (op) {
                case "archive" -> {
                    var request = new ArchiveRequest(read(data, "key", ArchiveKey.class),
                            read(data, "draft", Write.class), read(data, "origin", View.class),
                            read(data, "remaining", java.time.Duration.class), live);
                    yield ((ArchiveEngine) context).prepareArchive(request);
                }
                case "publish" -> processWrite(data, true);
                case "window" -> context.getContextWindow(read(data, "round", RoundInput.class),
                        data.get("use").getAsString());
                default -> callStorage(op, data);
            };
        }

        private CompletionStage<?> callStorage(String op, JsonObject data) {
            if (context instanceof ContextPorts ports) {
                return switch (op) {
                    case "process" -> completedStage(ports.process.apply(read(data, "write", Write.class),
                            read(data, "origin", View.class)).segment());
                    case "persist" -> ports.persist.apply(read(data, "write", Write.class));
                    case "lookup" -> ports.lookup.apply(data.get("commitId").getAsString());
                    default -> throw new IllegalArgumentException(op);
                };
            }
            return "process".equals(op) ? processWrite(data, false) : pendingReceipts(op, data);
        }

        private CompletionStage<Map<String,Receipt>> pendingReceipts(String op, JsonObject data) {
            String commit = "lookup".equals(op) ? data.get("commitId").getAsString()
                    : data.getAsJsonObject("write").get("commitId").getAsString();
            var receipts = pending.get(commit);
            if (receipts == null) return completedStage(Map.of());
            return receipts.whenComplete((result, error) -> pending.remove(commit, receipts));
        }

        private CompletionStage<?> processWrite(JsonObject data, boolean approved) {
            var write = read(data, "write", Write.class);
            var receipts = new CompletableFuture<Map<String,Receipt>>();
            pending.put(write.commitId(), receipts);
            try {
                var origin = read(data, "origin", View.class);
                if (approved) {
                    var result = ((ArchiveEngine) context).publishPrepared(write, origin,
                            this::repairAllowed, receipts::complete);
                    return completedStage(result);
                }
                var after = context.addMessages(write, origin, this::repairAllowed, receipts::complete);
                var history = after.history();
                return completedStage(history.subList(history.size() - write.segment().size(), history.size()));
            } catch (Throwable error) {
                if (approved) pending.remove(write.commitId(), receipts);
                receipts.completeExceptionally(error);
                throw error;
            }
        }

        // 持久化回调可能晚于 close，须在尝试修复时读取当前代际的关闭状态。
        private boolean repairAllowed() {
            return !closed;
        }

        CompletionStage<Void> close() {
            closed = true;
            pending.values().forEach(receipt -> receipt.cancel(false));
            pending.clear();
            return context.close();
        }
    }
}
