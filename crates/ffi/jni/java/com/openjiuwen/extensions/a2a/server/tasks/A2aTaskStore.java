/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.tasks;

import org.a2aproject.sdk.server.tasks.TaskStore;

/**
 * OpenJiuwen-facing A2A task persistence SPI.
 *
 * <p>Demo / Spring Boot starter code should depend on this type (not
 * {@link org.a2aproject.sdk.server.tasks.TaskStore} directly). Implementations may still
 * reuse the official SDK contract underneath.</p>
 *
 * <p>The {@link #redis(String)} factory builds a {@link RedisA2aTaskStore}
 * from a {@code redis://host:port} url; the Spring auto-config calls it
 * when {@code jiuwen.a2a.task-store.redis-url} is set.
 */
public interface A2aTaskStore extends TaskStore {

    /**
     * Build a redis-backed task store from a {@code redis://host:port} url.
     * Faithful port of the cockpit {@code A2aTaskStore.redis(String)} static
     * factory — delegates to {@link RedisA2aTaskStore#fromRedisUrl(String)}.
     */
    static A2aTaskStore redis(String redisUrl) {
        return RedisA2aTaskStore.fromRedisUrl(redisUrl);
    }
}
