/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.StringJoiner;

/**
 * Structured performance spans for A2A client/server flows.
 *
 * <p>Log prefix {@code [A2A-TIMING]} is grep-friendly for latency analysis alongside
 * {@code [A2A-JSON]} protocol traces.
 */
public final class A2aTimingLog {

    private static final Logger LOG = LoggerFactory.getLogger(A2aTimingLog.class);

    private A2aTimingLog() {
    }

    public static Span clientSpan(String agentName) {
        return new Span("client", agentName);
    }

    public static Span serverSpan(String taskId) {
        return new Span("server", taskId);
    }

    public static void logClientPhase(
            String agentName,
            String phase,
            long sinceStartMs,
            Long phaseDurationMs,
            Map<String, ?> extra) {
        log("client", agentName, phase, sinceStartMs, phaseDurationMs, extra);
    }

    public static void logServerPhase(
            String taskId,
            String phase,
            long sinceStartMs,
            Long phaseDurationMs,
            Map<String, ?> extra) {
        log("server", taskId, phase, sinceStartMs, phaseDurationMs, extra);
    }

    private static void log(
            String side,
            String subject,
            String phase,
            long sinceStartMs,
            Long phaseDurationMs,
            Map<String, ?> extra) {
        StringJoiner joiner = new StringJoiner(", ");
        joiner.add("side=" + side);
        joiner.add("phase=" + phase);
        if (subject != null && !subject.isBlank()) {
            if ("client".equals(side)) {
                joiner.add("agent=" + subject);
            } else {
                joiner.add("taskId=" + subject);
            }
        }
        joiner.add("since_start_ms=" + sinceStartMs);
        if (phaseDurationMs != null) {
            joiner.add("duration_ms=" + phaseDurationMs);
        }
        if (extra != null) {
            extra.forEach((key, value) -> {
                if (value != null) {
                    joiner.add(key + "=" + value);
                }
            });
        }
        LOG.info("[A2A-TIMING] {}", joiner);
    }

    /**
     * Lightweight stopwatch for a single A2A invocation.
     */
    public static final class Span {

        private final String side;
        private final String subject;
        private final long startNanos = System.nanoTime();
        private long lastMarkNanos = startNanos;

        private Span(String side, String subject) {
            this.side = side;
            this.subject = subject;
        }

        public void mark(String phase) {
            mark(phase, Map.of());
        }

        public void mark(String phase, Map<String, ?> extra) {
            long now = System.nanoTime();
            long sinceStartMs = elapsedMs(startNanos, now);
            long phaseDurationMs = elapsedMs(lastMarkNanos, now);
            lastMarkNanos = now;
            if ("client".equals(side)) {
                logClientPhase(subject, phase, sinceStartMs, phaseDurationMs, extra);
            } else {
                logServerPhase(subject, phase, sinceStartMs, phaseDurationMs, extra);
            }
        }

        public long elapsedSinceStartMs() {
            return elapsedMs(startNanos, System.nanoTime());
        }

        public void complete(String phase, Map<String, ?> extra) {
            long now = System.nanoTime();
            long sinceStartMs = elapsedMs(startNanos, now);
            long phaseDurationMs = elapsedMs(lastMarkNanos, now);
            if ("client".equals(side)) {
                logClientPhase(subject, phase, sinceStartMs, phaseDurationMs, extra);
            } else {
                logServerPhase(subject, phase, sinceStartMs, phaseDurationMs, extra);
            }
        }

        public void complete(String phase) {
            complete(phase, Map.of());
        }
    }

    public static Map<String, Object> extra(String key, Object value) {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put(key, value);
        return map;
    }

    public static Map<String, Object> extra(Map<String, ?> source) {
        Map<String, Object> map = new LinkedHashMap<>();
        if (source != null) {
            source.forEach((key, value) -> {
                if (value != null) {
                    map.put(key, value);
                }
            });
        }
        return map;
    }

    private static long elapsedMs(long startNanos, long endNanos) {
        return (endNanos - startNanos) / 1_000_000L;
    }
}
