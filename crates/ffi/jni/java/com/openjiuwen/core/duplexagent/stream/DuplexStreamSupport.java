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
     * <p>The JNI {@code streamCb} thread is started lazily on the first
     * {@link Iterator#hasNext()} (after an optional flush yield), so a caller that
     * just sent SSE status is not immediately pinned into stream setup.
     *
     * @return iterator, or {@code null} when {@code jniAgent} is null
     */
    @SuppressWarnings("unchecked")
    public static Iterator<Object> streamViaCallback(
            JniDuplexReActAgent jniAgent,
            Gson gson,
            String inputsJson,
            String conversationId,
            String agentId) {
        if (jniAgent == null) {
            return null;
        }
        LinkedBlockingQueue<Object> chunkQueue = new LinkedBlockingQueue<>();
        AtomicBoolean completed = new AtomicBoolean(false);
        AtomicBoolean started = new AtomicBoolean(false);
        final Object streamEnd = new Object();
        final long yieldNanos = flushYieldNanos();

        JniStreamCallback cb = (type, payloadJson) -> {
            try {
                Object parsed = gson.fromJson(payloadJson, Object.class);
                chunkQueue.put(hydrateFrame(parsed));
            } catch (Exception e) {
                Loggers.AGENT.warning("DuplexStreamSupport streamCb parse error: " + e.getMessage());
            }
        };

        final String threadName = "duplex-stream-" + (agentId != null ? agentId : "unknown");
        Runnable streamTask = () -> {
            try {
                jniAgent.streamCb(inputsJson, conversationId, cb);
            } catch (Exception e) {
                Loggers.AGENT.warning("DuplexStreamSupport streamCb failed: " + e.getMessage());
            } finally {
                completed.set(true);
                try {
                    chunkQueue.put(streamEnd);
                } catch (InterruptedException ignored) {
                    Thread.currentThread().interrupt();
                }
            }
        };

        return new Iterator<Object>() {
            private Object nextChunk = null;
            private boolean done = false;

            private void ensureStarted() {
                if (!started.compareAndSet(false, true)) {
                    return;
                }
                // Unmount Loom VT / yield carrier so Tomcat can flush SSE status
                // before JNI streamCb pins follow-on work.
                if (yieldNanos > 0L) {
                    LockSupport.parkNanos(yieldNanos);
                }
                Thread streamThread = new Thread(streamTask, threadName);
                streamThread.setDaemon(true);
                streamThread.start();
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
                try {
                    nextChunk = chunkQueue.take();
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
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
            return null;
        }
        try {
            Object root = gson.fromJson(chunksJson, Object.class);
            if (!(root instanceof List<?> list)) {
                return null;
            }
            List<Object> out = new ArrayList<>(list.size());
            for (Object item : list) {
                out.add(hydrateFrame(item));
            }
            return out;
        } catch (Exception e) {
            return null;
        }
    }
}
