/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.google.gson.Gson;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.jni.JniDuplexReActAgent;
import com.openjiuwen.jni.JniStreamCallback;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * JNI stream helpers for {@link DuplexReActAgent}: callback iterator + collect-all parse.
 */
final class DuplexStreamSupport {

    private DuplexStreamSupport() {
    }

    /**
     * True streaming via rust {@code streamCb}: queue-backed iterator of hydrated chunks.
     *
     * @return iterator, or {@code null} when {@code jniAgent} is null
     */
    @SuppressWarnings("unchecked")
    static Iterator<Object> streamViaCallback(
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
        final Object streamEnd = new Object();

        JniStreamCallback cb = (type, payloadJson) -> {
            try {
                Object parsed = gson.fromJson(payloadJson, Object.class);
                Object chunk = ControllerStreamHydrator.maybeHydrateAgentStreamEvent(parsed);
                if (chunk == null) {
                    chunk = ControllerStreamHydrator.hydrateControllerChunk(parsed);
                }
                chunkQueue.put(chunk != null ? chunk : parsed);
            } catch (Exception e) {
                Loggers.AGENT.warning("DuplexStreamSupport streamCb parse error: " + e.getMessage());
            }
        };

        Thread streamThread = new Thread(() -> {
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
        }, "duplex-stream-" + (agentId != null ? agentId : "unknown"));
        streamThread.setDaemon(true);
        streamThread.start();

        return new Iterator<Object>() {
            private Object nextChunk = null;
            private boolean done = false;

            @Override
            public boolean hasNext() {
                if (done) {
                    return false;
                }
                if (nextChunk != null) {
                    return true;
                }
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
     * Parse rust collect-all stream JSON array into hydrated chunk objects.
     *
     * @return list of chunks, or {@code null} when unusable
     */
    @SuppressWarnings("unchecked")
    static List<Object> parseStreamChunks(Gson gson, String chunksJson) {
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
                Object hydrated = ControllerStreamHydrator.maybeHydrateAgentStreamEvent(item);
                if (hydrated == null) {
                    hydrated = ControllerStreamHydrator.hydrateControllerChunk(item);
                }
                out.add(hydrated != null ? hydrated : item);
            }
            return out;
        } catch (Exception e) {
            return null;
        }
    }
}
