/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.store.kv;

import com.openjiuwen.jni.JniRedisStore;
import com.openjiuwen.spi.store.BaseKVStore;
import com.openjiuwen.spi.store.KVStorePipeline;

import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * Redis-backed key-value store.
 *
 * <p>Thin delegation shell (Phase 3d-5 sink). The behavioral core - set/get/
 * delete, exclusive set, prefix scan, batch delete, TTL/expiry - lives in the
 * Rust {@code InProcessRedisClient} (map-backed, mirrors Java's
 * {@code UrlBackedRedisClient}/{@code InMemoryKVStore}); this Java class holds a
 * Rust registry handle and forwards each {@link BaseKVStore} method across the
 * JNI boundary as JSON. No behavioral logic lives in Java (core rule: Rust
 * implements behavior, Java is a thin delegation glue layer).
 *
 * <p>The constructor's {@code redisClient} arg is retained for API compatibility
 * but the actual backend is the Rust in-process store. Real-Redis (Jedis/
 * Lettuce) client wiring is a deferred gap (3e) - not on the 3d-5 smoke or 3d-6
 * SystemAgent path (RedisStore backs A2A task stores only). {@link #pipeline()}
 * is likewise deferred.
 *
 * <p>Mirrors Python's {@code openjiuwen.extensions.store.kv.redis_store.RedisStore}.
 */
public class RedisStore extends BaseKVStore {

    private final Object redisClient;
    private final boolean isCluster;
    private final String handle;

    public RedisStore(Object redisClient) {
        this(redisClient, true);
    }

    /**
     * Build a store with no Java-side client object.
     *
     * <p>Preferred on the Rust backend: the behavioral core lives in the Rust
     * registry entry created by {@link JniRedisStore#create()}, and the
     * {@code redisClient} arg of {@link #RedisStore(Object)} is never invoked
     * (it exists only for API compatibility with the Java gold kernel, whose
     * {@code RedisStore} reflectively drives a real Jedis/Lettuce client).
     */
    public RedisStore() {
        this(null, false);
    }

    /** 公共构造器共用：requireClient 决定是否强制非空。 */
    private RedisStore(Object redisClient, boolean requireClient) {
        this.redisClient = requireClient
                ? Objects.requireNonNull(redisClient, "redisClient must not be null")
                : redisClient;
        this.isCluster = false;
        this.handle = JniRedisStore.create();
    }

    @Override
    public void set(String key, Object value) {
        JniRedisStore.set(handle, key, value);
    }

    @Override
    public boolean exclusiveSet(String key, Object value, Integer expiry) {
        return JniRedisStore.exclusiveSet(handle, key, value, expiry);
    }

    @Override
    public Object get(String key) {
        return JniRedisStore.get(handle, key);
    }

    @Override
    public boolean exists(String key) {
        return JniRedisStore.exists(handle, key);
    }

    @Override
    public void delete(String key) {
        JniRedisStore.delete(handle, key);
    }

    @Override
    public Map<String, Object> getByPrefix(String prefix) {
        return JniRedisStore.getByPrefix(handle, prefix);
    }

    @Override
    public void deleteByPrefix(String prefix, Integer batchSize) {
        JniRedisStore.deleteByPrefix(handle, prefix, batchSize);
    }

    @Override
    public List<Object> mget(List<String> keys) {
        return JniRedisStore.mget(handle, keys);
    }

    @Override
    public int batchDelete(List<String> keys, Integer batchSize) {
        return JniRedisStore.batchDelete(handle, keys, batchSize);
    }

    @Override
    public KVStorePipeline pipeline() {
        // Deferred (3e): the Rust in-process pipeline exists but the Java
        // KVStorePipeline surface isn't bridged yet. Not on the 3d-5/3d-6 path.
        throw new UnsupportedOperationException("RedisStore.pipeline not yet bridged (3e gap)");
    }

    @SuppressWarnings("unused")
    public Object getRedisClient() {
        return redisClient;
    }

    @SuppressWarnings("unused")
    private static List<Object> emptyList() {
        return Collections.emptyList();
    }
}
