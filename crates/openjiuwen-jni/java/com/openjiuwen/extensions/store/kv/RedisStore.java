/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.store.kv;

import com.openjiuwen.spi.store.BaseKVStore;
import com.openjiuwen.spi.store.KVStorePipeline;

import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * Redis-backed key-value store.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (ctor accepting a Redis
 * client, {@code set}/{@code get}/{@code delete}/{@code getByPrefix} plus the remaining
 * {@link BaseKVStore} contract) mirrors the vendored {@code openjiuwen_src} original so the
 * consuming app ({@code RedisA2aTaskStore} and {@code RedisA2aTaskStore.create(client)}) compiles
 * and operates unchanged. The behavioral backing (Redis reflection-based get/set/delete, cluster
 * detection, pipeline) sinks to Rust in Phase 3d; until then the production-exercised methods
 * throw {@link UnsupportedOperationException}.
 *
 * <p>Mirrors Python's {@code openjiuwen.extensions.store.kv.redis_store.RedisStore}.
 */
public class RedisStore extends BaseKVStore {

    private final Object redisClient;
    private final boolean isCluster;

    public RedisStore(Object redisClient) {
        this.redisClient = Objects.requireNonNull(redisClient, "redisClient must not be null");
        this.isCluster = false;
    }

    @Override
    public void set(String key, Object value) {
        throw new UnsupportedOperationException("RedisStore.set not wired until Phase 3d");
    }

    @Override
    public boolean exclusiveSet(String key, Object value, Integer expiry) {
        throw new UnsupportedOperationException("RedisStore.exclusiveSet not wired until Phase 3d");
    }

    @Override
    public Object get(String key) {
        throw new UnsupportedOperationException("RedisStore.get not wired until Phase 3d");
    }

    @Override
    public boolean exists(String key) {
        throw new UnsupportedOperationException("RedisStore.exists not wired until Phase 3d");
    }

    @Override
    public void delete(String key) {
        throw new UnsupportedOperationException("RedisStore.delete not wired until Phase 3d");
    }

    @Override
    public Map<String, Object> getByPrefix(String prefix) {
        throw new UnsupportedOperationException("RedisStore.getByPrefix not wired until Phase 3d");
    }

    @Override
    public void deleteByPrefix(String prefix, Integer batchSize) {
        throw new UnsupportedOperationException("RedisStore.deleteByPrefix not wired until Phase 3d");
    }

    @Override
    public List<Object> mget(List<String> keys) {
        throw new UnsupportedOperationException("RedisStore.mget not wired until Phase 3d");
    }

    @Override
    public int batchDelete(List<String> keys, Integer batchSize) {
        throw new UnsupportedOperationException("RedisStore.batchDelete not wired until Phase 3d");
    }

    @Override
    public KVStorePipeline pipeline() {
        throw new UnsupportedOperationException("RedisStore.pipeline not wired until Phase 3d");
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
