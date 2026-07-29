/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.progress;

import com.openjiuwen.core.common.logging.Loggers;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * Synchronizes MCP poll threads with DA progress delivery (ReAct + notify) for stages
 * that must complete before the runner blocks (e.g. {@code input_required}).
 */
public final class McpAsyncTaskProgressDeliveryLatch {

    private static final Map<String, CountDownLatch> LATCHES = new ConcurrentHashMap<>();

    private McpAsyncTaskProgressDeliveryLatch() {
    }

    public static String deliveryKey(String mcpTaskId, String stage) {
        return (mcpTaskId != null ? mcpTaskId : "?") + ":" + (stage != null ? stage : "?");
    }

    public static CountDownLatch register(String mcpTaskId, String stage) {
        String key = deliveryKey(mcpTaskId, stage);
        CountDownLatch latch = new CountDownLatch(1);
        LATCHES.put(key, latch);
        Loggers.AGENT.info("[MCP-TASK-PROGRESS-DA] latch registered key={}", key);
        return latch;
    }

    public static void complete(String mcpTaskId, String stage) {
        String key = deliveryKey(mcpTaskId, stage);
        CountDownLatch latch = LATCHES.remove(key);
        if (latch != null) {
            latch.countDown();
            Loggers.AGENT.info("[MCP-TASK-PROGRESS-DA] latch released key={}", key);
        }
    }

    public static boolean await(String mcpTaskId, String stage, long timeoutMs) throws InterruptedException {
        String key = deliveryKey(mcpTaskId, stage);
        CountDownLatch latch = LATCHES.get(key);
        if (latch == null) {
            Loggers.AGENT.warning("[MCP-TASK-PROGRESS-DA] latch missing key={}", key);
            return false;
        }
        boolean released = latch.await(timeoutMs, TimeUnit.MILLISECONDS);
        LATCHES.remove(key, latch);
        if (!released) {
            Loggers.AGENT.warning("[MCP-TASK-PROGRESS-DA] latch timeout key={}, timeoutMs={}", key, timeoutMs);
        }
        return released;
    }
}
