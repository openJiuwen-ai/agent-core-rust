/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.locks.ReentrantLock;
import java.util.function.Supplier;

/**
 * Per-session exclusive lock for the shared {@code default_context_id} message buffer.
 * <p>
 * Mirrors bbp {@code ContextMessageBuffer} {@link ReentrantLock} semantics without modifying
 * {@code openjiuwen_src}.
 */
public final class SessionSharedBufferLock {

    public static final String SHARED_CONTEXT_ID = "default_context_id";

    private static final ConcurrentHashMap<String, ReentrantLock> LOCKS = new ConcurrentHashMap<>();

    private SessionSharedBufferLock() {
    }

    public static boolean isSharedSessionBuffer(String contextId) {
        return contextId == null
                || contextId.isBlank()
                || SHARED_CONTEXT_ID.equals(contextId);
    }

    public static void removeSession(String sessionId) {
        if (sessionId != null) {
            LOCKS.remove(sessionId);
        }
    }

    public static void runExclusive(String sessionId, Runnable action) {
        withExclusive(sessionId, () -> {
            action.run();
            return null;
        });
    }

    public static <T> T withExclusive(String sessionId, Supplier<T> action) {
        ReentrantLock lock = lockFor(sessionId);
        lock.lock();
        try {
            return action.get();
        } finally {
            lock.unlock();
        }
    }

    private static ReentrantLock lockFor(String sessionId) {
        String key = sessionId != null && !sessionId.isBlank() ? sessionId : "default_session_id";
        return LOCKS.computeIfAbsent(key, ignored -> new ReentrantLock());
    }
}
