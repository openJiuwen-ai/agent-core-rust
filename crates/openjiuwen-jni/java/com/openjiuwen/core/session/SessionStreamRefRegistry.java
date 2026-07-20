/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Tracks active parallel streams and MCP async holds per session so checkpoint save
 * can be deferred until the last reference is released.
 */
public final class SessionStreamRefRegistry {

    private static final ConcurrentHashMap<String, AtomicInteger> REFS = new ConcurrentHashMap<>();

    private SessionStreamRefRegistry() {
    }

    public static void acquire(String sessionId) {
        if (sessionId == null) {
            return;
        }
        REFS.computeIfAbsent(sessionId, ignored -> new AtomicInteger(0)).incrementAndGet();
    }

    /**
     * @return remaining refs after decrement, or {@code 0} when none were held
     */
    public static int release(String sessionId) {
        if (sessionId == null) {
            return 0;
        }
        AtomicInteger refs = REFS.get(sessionId);
        if (refs == null) {
            return 0;
        }
        int remaining = refs.decrementAndGet();
        if (remaining <= 0) {
            REFS.remove(sessionId);
            return 0;
        }
        return remaining;
    }

    public static int getRefCount(String sessionId) {
        if (sessionId == null) {
            return 0;
        }
        AtomicInteger refs = REFS.get(sessionId);
        return refs != null ? refs.get() : 0;
    }

    /** Clears all refs; intended for unit tests only. */
    public static void clear() {
        REFS.clear();
    }
}
