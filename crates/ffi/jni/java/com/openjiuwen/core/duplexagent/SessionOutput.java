package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import java.util.Objects;
import java.util.Optional;
import java.util.concurrent.CompletionStage;
import java.util.function.BiConsumer;
import java.util.function.Function;

import static java.util.concurrent.CompletableFuture.completedStage;

/** 按原始输入查找输出端点。正常回答由 send/seal 交付，输入回执不携带播报内容。 */
public final class SessionOutput implements Output {
    private final Function<View, Endpoint> resolve;

    /** lookup 由会话连接表提供，不能用最新输入替代原始输入。 */
    public <T> SessionOutput(Function<View, T> lookup, Function<T, Endpoint> output) {
        Objects.requireNonNull(lookup);
        Objects.requireNonNull(output);
        resolve = view -> {
            T owner = lookup.apply(view);
            return owner == null ? null : output.apply(owner);
        };
    }

    @FunctionalInterface public interface Segment {
        CompletionStage<Void> send(View view, long sequence, String text);
    }

    @FunctionalInterface public interface Seal {
        void accept(View view, long cursor, String reason, String text);
    }

    /** 一个端点只绑定一次输入，可以收到 U 和多段 T。只拼接当前段，不决定哪些工具要合并。 */
    public static final class Endpoint {
        private final Segment chunk;
        private final Seal complete;
        private final BiConsumer<View, String> end;
        private final BiConsumer<View, RuntimeException> failed;

        public Endpoint(Segment chunk, Seal complete, BiConsumer<View, String> end,
                        BiConsumer<View, RuntimeException> failed) {
            this.chunk = Objects.requireNonNull(chunk);
            this.complete = Objects.requireNonNull(complete);
            this.end = Objects.requireNonNull(end);
            this.failed = Objects.requireNonNull(failed);
        }

        public Endpoint(Segment chunk, Seal complete) {
            this(chunk, complete, (view, reason) -> {}, (view, failure) -> {});
        }

        private final StringBuilder segment = new StringBuilder();
        private long part;
        private long sequence;
        private boolean sealed;

        private boolean select(View view) {
            if (view.segmentSeq() < part || view.segmentSeq() == part && sealed) return false;
            if (view.segmentSeq() != part) {
                part = view.segmentSeq();
                sequence = 0;
                sealed = false;
                segment.setLength(0);
            }
            return true;
        }

        private synchronized CompletionStage<Void> send(View view, long seq, String text) {
            if (!select(view) || seq <= sequence) return completedStage(null);
            if (seq != sequence + 1) throw new IllegalStateException("Missing output part");
            // 游标描述引擎交给端点的分段。观察者即使抛错，也要允许引擎按这个游标封口。
            sequence = seq;
            segment.append(text);
            return chunk.send(view, seq, text);
        }

        private synchronized CompletionStage<Void> seal(View view, long cursor, String reason) {
            if (select(view)) {
                if (cursor != sequence) throw new IllegalStateException("Incomplete output segment");
                sealed = true;
                String text = segment.toString();
                segment.setLength(0);
                complete.accept(view, cursor, reason, text);
            }
            return completedStage(null);
        }
    }

    private CompletionStage<Receipt> deliver(View view, String reason, Function<Endpoint, CompletionStage<Void>> action) {
        var endpoint = resolve.apply(view);
        if (endpoint == null)
            return completedStage(new Receipt(view.originId(), "CLOSED", "detached", view.revision(), Optional.empty()));
        try {
            return action.apply(endpoint).whenComplete((ignored, error) -> {
                if (error instanceof RuntimeException failure) endpoint.failed.accept(view, failure);
            }).thenApply(ignored -> new Receipt(view.originId(), "APPLIED", reason, view.revision(), Optional.empty()));
        } catch (RuntimeException failure) {
            endpoint.failed.accept(view, failure);
            throw failure;
        }
    }

    @Override public CompletionStage<Receipt> send(View view, long seq, String text) {
        return deliver(view, "", endpoint -> endpoint.send(view, seq, text));
    }
    @Override public CompletionStage<Receipt> seal(View view, long cursor, String completion) {
        return deliver(view, completion, endpoint -> endpoint.seal(view, cursor, completion));
    }
    @Override public CompletionStage<Receipt> end(View view, String reason) {
        return deliver(view, reason, endpoint -> {
            endpoint.end.accept(view, reason);
            return completedStage(null);
        });
    }
}
