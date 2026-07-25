/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.store.kv;

import redis.clients.jedis.Jedis;
import redis.clients.jedis.JedisPool;
import redis.clients.jedis.params.ScanParams;
import redis.clients.jedis.params.SetParams;
import redis.clients.jedis.resps.ScanResult;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Minimal Jedis adapter exposing the method surface expected by
 * {@code com.openjiuwen.extensions.store.kv.RedisStore}.
 */
final class JedisStandaloneRedisClient implements AutoCloseable {

    private final JedisPool pool;

    JedisStandaloneRedisClient(JedisPool pool) {
        this.pool = pool;
    }

    public void set(String key, Object value) {
        try (Jedis jedis = pool.getResource()) {
            writeValue(jedis, key, value, false, null);
        }
    }

    public boolean set(String key, Object value, boolean nx, Integer expiry) {
        try (Jedis jedis = pool.getResource()) {
            return writeValue(jedis, key, value, nx, expiry);
        }
    }

    public Object get(String key) {
        try (Jedis jedis = pool.getResource()) {
            byte[] keyBytes = keyBytes(key);
            byte[] raw = jedis.get(keyBytes);
            if (raw != null) {
                return raw;
            }
            return jedis.get(key);
        }
    }

    public long exists(String key) {
        try (Jedis jedis = pool.getResource()) {
            return jedis.exists(key) ? 1L : 0L;
        }
    }

    public long delete(String... keys) {
        if (keys == null || keys.length == 0) {
            return 0L;
        }
        try (Jedis jedis = pool.getResource()) {
            return jedis.del(keys);
        }
    }

    public List<Object> mget(String... keys) {
        if (keys == null || keys.length == 0) {
            return List.of();
        }
        try (Jedis jedis = pool.getResource()) {
            List<Object> results = new ArrayList<>(keys.length);
            for (String key : keys) {
                results.add(get(key));
            }
            return results;
        }
    }

    public List<String> scanIter(String pattern) {
        try (Jedis jedis = pool.getResource()) {
            ScanParams params = new ScanParams().match(pattern).count(256);
            String cursor = ScanParams.SCAN_POINTER_START;
            List<String> keys = new ArrayList<>();
            do {
                ScanResult<String> result = jedis.scan(cursor, params);
                keys.addAll(result.getResult());
                cursor = result.getCursor();
            } while (!ScanParams.SCAN_POINTER_START.equals(cursor));
            keys.sort(String::compareTo);
            return keys;
        }
    }

    public boolean expire(String key, int ttlSeconds) {
        try (Jedis jedis = pool.getResource()) {
            return jedis.expire(key, ttlSeconds) == 1L;
        }
    }

    public JedisPipelineAdapter pipeline() {
        return new JedisPipelineAdapter(pool);
    }

    @Override
    public void close() {
        pool.close();
    }

    private static byte[] keyBytes(String key) {
        return key.getBytes(StandardCharsets.UTF_8);
    }

    private static String stringify(Object value) {
        return value == null ? "" : String.valueOf(value);
    }

    private static boolean writeValue(Jedis jedis, String key, Object value, boolean nx, Integer expiry) {
        if (value instanceof byte[] bytes) {
            byte[] keyBytes = keyBytes(key);
            if (expiry != null && expiry > 0) {
                SetParams params = SetParams.setParams().ex(expiry);
                if (nx) {
                    params = params.nx();
                }
                return "OK".equalsIgnoreCase(jedis.set(keyBytes, bytes, params));
            }
            if (nx) {
                return "OK".equalsIgnoreCase(jedis.set(keyBytes, bytes, SetParams.setParams().nx()));
            }
            jedis.set(keyBytes, bytes);
            return true;
        }

        String text = stringify(value);
        if (expiry != null && expiry > 0) {
            if (nx) {
                return "OK".equalsIgnoreCase(jedis.set(key, text, SetParams.setParams().nx().ex(expiry)));
            }
            return "OK".equalsIgnoreCase(jedis.setex(key, expiry, text));
        }
        if (nx) {
            return jedis.setnx(key, text) == 1L;
        }
        jedis.set(key, text);
        return true;
    }

    static final class JedisPipelineAdapter {
        private final JedisPool pool;
        private final List<Runnable> operations = new ArrayList<>();

        JedisPipelineAdapter(JedisPool pool) {
            this.pool = pool;
        }

        public JedisPipelineAdapter expire(String key, int ttlSeconds) {
            operations.add(() -> {
                try (Jedis jedis = pool.getResource()) {
                    jedis.expire(key, ttlSeconds);
                }
            });
            return this;
        }

        public List<Object> execute() {
            operations.forEach(Runnable::run);
            operations.clear();
            return List.of();
        }
    }
}
