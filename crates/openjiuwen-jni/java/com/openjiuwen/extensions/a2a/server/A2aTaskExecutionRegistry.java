/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentMap;

/**
 * Tracks in-flight A2A server executions by task id so {@link A2aAgentHandler#cancel(String)}
 * can interrupt the worker thread.
 */
final class A2aTaskExecutionRegistry {

    private static final Logger LOG = LoggerFactory.getLogger(A2aTaskExecutionRegistry.class);
    private static final A2aTaskExecutionRegistry GLOBAL = new A2aTaskExecutionRegistry();

    private final ConcurrentMap<String, Thread> activeThreads = new ConcurrentHashMap<>();

    static A2aTaskExecutionRegistry global() {
        return GLOBAL;
    }

    void register(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return;
        }
        activeThreads.put(taskId, Thread.currentThread());
        LOG.debug("[A2A-CANCEL] registered taskId={} thread={}", taskId, Thread.currentThread().getName());
    }

    void unregister(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return;
        }
        activeThreads.remove(taskId, Thread.currentThread());
        LOG.debug("[A2A-CANCEL] unregistered taskId={}", taskId);
    }

    boolean cancel(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return false;
        }
        Thread worker = activeThreads.get(taskId);
        if (worker == null) {
            LOG.info("[A2A-CANCEL] no active worker for taskId={}", taskId);
            return false;
        }
        worker.interrupt();
        LOG.info("[A2A-CANCEL] interrupted worker for taskId={}, thread={}", taskId, worker.getName());
        return true;
    }
}
