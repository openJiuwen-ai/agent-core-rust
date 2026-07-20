/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import java.lang.reflect.Method;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

/**
 * Executor helpers for matcher / LLM parallel coordination.
 */
final class CoordinatorExecutors {

    private CoordinatorExecutors() {
    }

    static ExecutorService newDaemonCachedPool(String namePrefix) {
        if (Runtime.version().feature() >= 21) {
            try {
                Method factory = Executors.class.getMethod("newVirtualThreadPerTaskExecutor");
                return (ExecutorService) factory.invoke(null);
            } catch (ReflectiveOperationException ignored) {
                // Fall through to platform thread pool on JDK 17 or reflection failure.
            }
        }
        return Executors.newCachedThreadPool(r -> {
            Thread thread = new Thread(r, namePrefix);
            thread.setDaemon(true);
            return thread;
        });
    }

    static void shutdownQuietly(ExecutorService executor) {
        if (executor == null) {
            return;
        }
        executor.shutdown();
        try {
            if (!executor.awaitTermination(5, TimeUnit.SECONDS)) {
                executor.shutdownNow();
            }
        } catch (InterruptedException e) {
            executor.shutdownNow();
            Thread.currentThread().interrupt();
        }
    }
}
