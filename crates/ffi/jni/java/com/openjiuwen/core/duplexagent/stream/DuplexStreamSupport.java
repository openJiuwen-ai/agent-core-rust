/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.stream;

import com.google.gson.Gson;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.jni.JniDuplexReActAgent;
import com.openjiuwen.jni.JniStreamCallback;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.locks.LockSupport;

/**
 * JNI stream helpers for {@link DuplexReActAgent}: callback iterator + collect-all parse.
 */
public final class DuplexStreamSupport {

    /**
     * Park duration before starting {@code streamCb} on first {@link Iterator#hasNext()}.
     * Lets a Loom VT that just wrote {@code SseEmitter} status unmount so Tomcat can
     * flush status bytes (without this, L2 TTFB is often ~0.5–1s). Default 50ms;
     * set {@code 0} to disable. Property: {@code openjiuwen.duplex.sse.flushYieldNanos}.
     */
    private static final long DEFAULT_FLUSH_YIELD_NANOS = 50_000_000L;

    private DuplexStreamSupport() {
    }

    private static long flushYieldNanos() {
        String raw = System.getProperty("openjiuwen.duplex.sse.flushYieldNanos");
        if (raw == null || raw.isBlank()) {
            return DEFAULT_FLUSH_YIELD_NANOS;
        }
        try {
            return Math.max(0L, Long.parseLong(raw.trim()));
        } catch (NumberFormatException e) {
            return DEFAULT_FLUSH_YIELD_NANOS;
        }
    }

    /**
     * True streaming via rust {@code streamCb}: queue-backed iterator of hydrated chunks.
     *
     * <p>The JNI {@code streamCb} task is started lazily on the first
     * {@link Iterator#hasNext()} (after an optional flush yield), so a caller that
     * just sent SSE status is not immediately pinned into stream setup.
     *
     * @return the chunk iterator; {@link java.util.Optional#empty()} when
     *         {@code jniAgent} is null and the caller must fall back to the Java path
     */
    public static java.util.Optional<Iterator<Object>> streamViaCallback(
            JniDuplexReActAgent jniAgent,
            Gson gson,
            String inputsJson,
            String conversationId,
            String agentId) {
        if (jniAgent == null) {
            return java.util.Optional.empty();
        }
        LinkedBlockingQueue<Object> chunkQueue = new LinkedBlockingQueue<>();

        JniStreamCallback cb = (type, payloadJson) -> {
            try {
                Object parsed = gson.fromJson(payloadJson, Object.class);
                chunkQueue.put(hydrateFrame(parsed));
            } catch (InterruptedException | IllegalStateException e) {
                Loggers.AGENT.warning("DuplexStreamSupport streamCb parse error: " + e.getMessage());
            }
        };

        // 后台任务收尾时置真，并投放 streamEnd 哨兵：hasNext() 读它作为
        // “不会再有数据”的第二重信号，哨兵入队本身被中断时也不会永久阻塞在空队列上。
        AtomicBoolean completed = new AtomicBoolean(false);
        final Object streamEnd = new Object();
        Runnable streamTask = () -> {
            try {
                jniAgent.streamCb(inputsJson, conversationId, cb);
            } catch (IllegalStateException e) {
                Loggers.AGENT.warning("DuplexStreamSupport streamCb failed: " + e.getMessage());
            } finally {
                completed.set(true);
                try {
                    chunkQueue.put(streamEnd);
                } catch (InterruptedException ignored) {
                    // 入队被中断：completed 已置真，消费侧据此收尾。
                }
            }
        };

        return java.util.Optional.of(chunkIterator(chunkQueue, streamEnd, completed, streamTask, agentId));
    }

    /** 队列迭代器：首次 hasNext 时起后台任务，取到哨兵或后台已收尾即结束。 */
    private static Iterator<Object> chunkIterator(LinkedBlockingQueue<Object> chunkQueue, Object streamEnd,
            AtomicBoolean completed, Runnable streamTask, String agentId) {
        return new Iterator<Object>() {
            /** 每个 iterator 一份、跨多次 hasNext() 共享：保证 streamTask 只启动一次。 */
            private final AtomicBoolean started = new AtomicBoolean(false);
            private Object nextChunk = null;
            private boolean done = false;

            private void ensureStarted() {
                if (!started.compareAndSet(false, true)) {
                    return;
                }
                // Unmount Loom VT / yield carrier so Tomcat can flush SSE status
                // before JNI streamCb pins follow-on work.
                final long yieldNanos = flushYieldNanos();
                if (yieldNanos > 0L) {
                    LockSupport.parkNanos(yieldNanos);
                }
                // 流式线程不再手工命名，agentId 改记一条 debug 日志保留归属信息。
                Loggers.AGENT.debug("[duplex-stream] start agentId={}", agentId);
                java.util.concurrent.CompletableFuture.runAsync(streamTask);
            }

            @Override
            public boolean hasNext() {
                if (done) {
                    return false;
                }
                if (nextChunk != null) {
                    return true;
                }
                ensureStarted();
                // 后台已收尾且队列已空：不会再有 chunk 入队，直接结束。
                if (completed.get() && chunkQueue.isEmpty()) {
                    done = true;
                    return false;
                }
                try {
                    nextChunk = chunkQueue.take();
                } catch (InterruptedException e) {
                    done = true;
                    return false;
                }
                if (nextChunk == streamEnd) {
                    nextChunk = null;
                    done = true;
                    return false;
                }
                return true;
            }

            @Override
            public Object next() {
                if (!hasNext()) {
                    throw new java.util.NoSuchElementException("stream exhausted");
                }
                Object chunk = nextChunk;
                nextChunk = null;
                return chunk;
            }
        };
    }


    /**
     * Rebuild one rust stream frame into the runtime type java's
     * {@code ParallelControllerStreamIterator} would have yielded:
     * {@link com.openjiuwen.core.duplexagent.stream.AgentStreamEvent},
     * {@link com.openjiuwen.core.controller.schema.ControllerOutputChunk}, or a raw
     * {@link com.openjiuwen.core.session.stream.OutputSchema}.
     *
     * <p>The {@code OutputSchema} step is load-bearing: consumers branch on the
     * runtime type, and {@code SystemAgentService.extractClientStreamEvent} drops
     * a round's token deltas via {@code rawChunk instanceof OutputSchema &&
     * "llm_output".equals(schema.getType())}. Falling through to the bare parsed
     * map fails that check and turns the background-completion round into a
     * spurious {@code System Agent} bubble.
     *
     * @param parsed the deserialized frame map
     * @return the hydrated frame, or {@code parsed} when no shape matches
     */
    private static Object hydrateFrame(Object parsed) {
        Object chunk = ControllerStreamHydrator.maybeHydrateAgentStreamEvent(parsed);
        if (chunk == null) {
            chunk = ControllerStreamHydrator.hydrateControllerChunk(parsed);
        }
        if (chunk == null) {
            chunk = ControllerStreamHydrator.maybeHydrateOutputSchema(parsed);
        }
        return chunk != null ? chunk : parsed;
    }

    /**
     * Parse rust collect-all stream JSON array into hydrated chunk objects.
     *
     * @return list of chunks, or {@code null} when unusable
     */
    @SuppressWarnings("unchecked")
    public static List<Object> parseStreamChunks(Gson gson, String chunksJson) {
        if (chunksJson == null || chunksJson.isBlank()) {
            return new ArrayList<>();
        }
        try {
            Object root = gson.fromJson(chunksJson, Object.class);
            if (!(root instanceof List<?> list)) {
                return new ArrayList<>();
            }
            List<Object> out = new ArrayList<>(list.size());
            for (Object item : list) {
                out.add(hydrateFrame(item));
            }
            return out;
        } catch (IllegalStateException e) {
            return new ArrayList<>();
        }
    }
}
