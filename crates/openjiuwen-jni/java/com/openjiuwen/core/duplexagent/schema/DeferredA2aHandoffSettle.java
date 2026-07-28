/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.common.logging.Loggers;

import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/**
 * Bridges a superseded A2A host's {@code background_delegation_handoff} to a later domain-agent
 * U*d → A*d settle. The host React exits with a non-settling handoff; the A2A executor waits here
 * until the background React finishes and {@link #complete(String, Map)} publishes the real
 * {@code answer}/{@code error} payload back to SA.
 */
public final class DeferredA2aHandoffSettle {

    public static final String RESULT_TYPE_DELEGATION_PROGRESS = "delegation_progress";

    public static final String DEFERRED_HANDOFF_TIMEOUT_PROPERTY =
            "openjiuwen.a2a.deferred-handoff-timeout-seconds";

    private static final long DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS = 600L;

    private static final ConcurrentHashMap<String, CompletableFuture<Map<String, Object>>> PENDING =
            new ConcurrentHashMap<>();

    private static final ThreadLocal<String> CURRENT_A2A_TASK_ID = new ThreadLocal<>();

    private DeferredA2aHandoffSettle() {
    }

    /** Bound for the duration of an A2A handler invoke / stream on this worker thread. */
    public static void bindA2aTaskId(String a2aTaskId) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            CURRENT_A2A_TASK_ID.remove();
            return;
        }
        CURRENT_A2A_TASK_ID.set(a2aTaskId);
    }

    public static void clearA2aTaskId() {
        CURRENT_A2A_TASK_ID.remove();
    }

    public static String currentA2aTaskId() {
        return CURRENT_A2A_TASK_ID.get();
    }

    /**
     * Opens a settle slot for {@code a2aTaskId}. Idempotent: returns the existing future when
     * already registered.
     */
    public static CompletableFuture<Map<String, Object>> register(String a2aTaskId) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return CompletableFuture.completedFuture(Map.of());
        }
        CompletableFuture<Map<String, Object>> created = new CompletableFuture<>();
        CompletableFuture<Map<String, Object>> existing = PENDING.putIfAbsent(a2aTaskId, created);
        if (existing != null) {
            Loggers.AGENT.info(
                    "[DEFERRED-SETTLE] register reuse pending slot taskId={}", a2aTaskId);
            return existing;
        }
        Loggers.AGENT.info("[DEFERRED-SETTLE] register new pending slot taskId={}", a2aTaskId);
        return created;
    }

    public static boolean hasPending(String a2aTaskId) {
        return a2aTaskId != null && !a2aTaskId.isBlank() && PENDING.containsKey(a2aTaskId);
    }

    public static boolean complete(String a2aTaskId, Map<String, Object> result) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return false;
        }
        CompletableFuture<Map<String, Object>> future = PENDING.get(a2aTaskId);
        if (future == null) {
            Loggers.AGENT.warning(
                    "No deferred A2A handoff settle pending for taskId={}", a2aTaskId);
            return false;
        }
        Map<String, Object> payload = result != null ? result : Map.of();
        future.complete(payload);
        Loggers.AGENT.info(
                "[DEFERRED-SETTLE] complete slot taskId={} resultType={} outputLen={}",
                a2aTaskId,
                payload.get("result_type"),
                payload.get("output") != null ? String.valueOf(payload.get("output")).length() : 0);
        return true;
    }

    public static void fail(String a2aTaskId, Throwable error) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return;
        }
        String message = error != null && error.getMessage() != null && !error.getMessage().isBlank()
                ? error.getMessage()
                : "deferred U*d settle failed";
        // Prefer settle with a short error answer so SA placeholder is closed promptly
        // instead of waiting out the A2A deferred timeout with leave-open.
        complete(a2aTaskId, Map.of(
                "result_type", "answer",
                "output", "后台委派收尾失败：" + message,
                "error", true));
    }

    /**
     * Blocks until {@link #complete} / {@link #fail} or timeout. Returns null when no slot was
     * registered or the wait timed out without a result.
     */
    public static Map<String, Object> await(String a2aTaskId, long timeout, TimeUnit unit) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return null;
        }
        CompletableFuture<Map<String, Object>> future = PENDING.get(a2aTaskId);
        if (future == null) {
            return null;
        }
        try {
            Map<String, Object> result = future.get(timeout, unit);
            PENDING.remove(a2aTaskId, future);
            return result;
        } catch (TimeoutException e) {
            PENDING.remove(a2aTaskId, future);
            Loggers.AGENT.warning(
                    "Timed out waiting for deferred A2A handoff settle taskId={}", a2aTaskId);
            return null;
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            PENDING.remove(a2aTaskId, future);
            return null;
        } catch (Exception e) {
            PENDING.remove(a2aTaskId, future);
            Loggers.AGENT.warning(
                    "Deferred A2A handoff settle failed taskId={}: {}",
                    a2aTaskId,
                    e.getMessage());
            return null;
        }
    }

    /** Test helper. */
    public static void clearAll() {
        PENDING.clear();
        CURRENT_A2A_TASK_ID.remove();
    }

    public static boolean isDelegationProgressType(Object resultType) {
        return resultType != null
                && RESULT_TYPE_DELEGATION_PROGRESS.equalsIgnoreCase(String.valueOf(resultType).trim());
    }

    public static long resolveDeferredHandoffTimeoutSeconds() {
        String configured = System.getProperty(DEFERRED_HANDOFF_TIMEOUT_PROPERTY);
        if (configured != null && !configured.isBlank()) {
            try {
                return Long.parseLong(configured.trim());
            } catch (NumberFormatException ignored) {
                // fall through
            }
        }
        return DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS;
    }
}
