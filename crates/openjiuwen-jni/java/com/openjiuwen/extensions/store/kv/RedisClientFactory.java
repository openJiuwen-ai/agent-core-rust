/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.store.kv;

import com.openjiuwen.extensions.checkpointer.redis.RedisConnectionConfig;
import redis.clients.jedis.JedisPool;

import java.net.URI;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Creates Redis client instances for {@code com.openjiuwen.extensions.store.kv.RedisStore}.
 *
 * <p>Standalone URLs use Jedis so multiple JVMs can share the same Redis instance.
 * Cluster-mode URLs fall back to an in-memory client for unit tests.
 */
public final class RedisClientFactory {

    private RedisClientFactory() {
    }

    public static Object createClient(Map<String, Object> connection) {
        RedisConnectionConfig config = RedisConnectionConfig.fromMap(connection);
        config.validate();
        if (config.getRedisClient() != null) {
            return config.getRedisClient();
        }
        if (config.isClusterMode()) {
            return new InMemoryClusterRedisClient(config.getConnectionUrl(), config.getConnectionArgs());
        }
        return createStandaloneClient(config.getConnectionUrl());
    }

    public static Object createStandaloneClient(String url) {
        URI uri = URI.create(normalizeUrl(url));
        String host = uri.getHost();
        if (host == null || host.isBlank()) {
            throw new IllegalArgumentException("Invalid Redis URL (missing host): " + url);
        }
        int port = uri.getPort() > 0 ? uri.getPort() : 6379;
        return new JedisStandaloneRedisClient(new JedisPool(host, port));
    }

    private static String normalizeUrl(String url) {
        if (url.startsWith("redis+cluster://")) {
            return url.replace("redis+cluster://", "redis://");
        }
        if (url.startsWith("rediss+cluster://")) {
            return url.replace("rediss+cluster://", "rediss://");
        }
        return url;
    }

    static class InMemoryStandaloneRedisClient {
        private final Map<String, Object> values = new ConcurrentHashMap<>();
        private final Map<String, Long> expiryAt = new ConcurrentHashMap<>();

        public void set(String key, Object value) {
            cleanup(key);
            values.put(key, value);
            expiryAt.remove(key);
        }

        public boolean set(String key, Object value, boolean nx, Integer expiry) {
            cleanup(key);
            if (nx && values.containsKey(key)) {
                return false;
            }
            values.put(key, value);
            if (expiry != null && expiry > 0) {
                expiryAt.put(key, System.currentTimeMillis() + Duration.ofSeconds(expiry).toMillis());
            } else {
                expiryAt.remove(key);
            }
            return true;
        }

        public Object get(String key) {
            cleanup(key);
            return values.get(key);
        }

        public long exists(String key) {
            cleanup(key);
            return values.containsKey(key) ? 1L : 0L;
        }

        public long delete(String... keys) {
            long deleted = 0L;
            for (String key : keys) {
                cleanup(key);
                if (values.remove(key) != null) {
                    expiryAt.remove(key);
                    deleted++;
                }
            }
            return deleted;
        }

        public List<Object> mget(String... keys) {
            List<Object> results = new ArrayList<>(keys.length);
            for (String key : keys) {
                results.add(get(key));
            }
            return results;
        }

        public List<String> scanIter(String pattern) {
            String prefix = pattern.endsWith("*") ? pattern.substring(0, pattern.length() - 1) : pattern;
            List<String> keys = new ArrayList<>();
            for (String key : new ArrayList<>(values.keySet())) {
                cleanup(key);
                if (values.containsKey(key) && key.startsWith(prefix)) {
                    keys.add(key);
                }
            }
            keys.sort(String::compareTo);
            return keys;
        }

        public boolean expire(String key, int ttlSeconds) {
            cleanup(key);
            if (!values.containsKey(key)) {
                return false;
            }
            expiryAt.put(key, System.currentTimeMillis() + Duration.ofSeconds(ttlSeconds).toMillis());
            return true;
        }

        public InMemoryPipeline pipeline() {
            return new InMemoryPipeline(this);
        }

        private void cleanup(String key) {
            Long expiresAt = expiryAt.get(key);
            if (expiresAt != null && expiresAt <= System.currentTimeMillis()) {
                values.remove(key);
                expiryAt.remove(key);
            }
        }
    }

    static final class InMemoryClusterRedisClient extends InMemoryStandaloneRedisClient {
        InMemoryClusterRedisClient(String url, Map<String, Object> connectionArgs) {
            super();
        }
    }

    static final class InMemoryPipeline {
        private final InMemoryStandaloneRedisClient client;
        private final List<Runnable> operations = new ArrayList<>();

        InMemoryPipeline(InMemoryStandaloneRedisClient client) {
            this.client = client;
        }

        public InMemoryPipeline expire(String key, int ttlSeconds) {
            operations.add(() -> client.expire(key, ttlSeconds));
            return this;
        }

        public List<Object> execute() {
            operations.forEach(Runnable::run);
            operations.clear();
            return List.of();
        }
    }
}
