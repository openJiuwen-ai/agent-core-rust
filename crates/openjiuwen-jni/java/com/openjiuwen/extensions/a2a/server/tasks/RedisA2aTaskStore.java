/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.tasks;

import com.openjiuwen.extensions.store.kv.RedisClientFactory;
import com.openjiuwen.extensions.store.kv.RedisKvTextUtil;
import com.openjiuwen.extensions.store.kv.RedisStore;
import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.jsonrpc.common.wrappers.ListTasksResult;
import org.a2aproject.sdk.server.tasks.TaskStateProvider;
import org.a2aproject.sdk.server.tasks.TaskStore;
import org.a2aproject.sdk.spec.ListTasksParams;
import org.a2aproject.sdk.spec.Task;
import org.a2aproject.sdk.spec.TaskState;
import org.a2aproject.sdk.spec.TaskStatus;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;

/**
 * Redis-backed A2A {@link TaskStore} for multi-instance Navi deployments.
 */
public final class RedisA2aTaskStore implements TaskStore, TaskStateProvider {

    private static final Logger LOG = LoggerFactory.getLogger(RedisA2aTaskStore.class);
    private static final String KEY_PREFIX = "openjiuwen:a2a:task:";

    private final RedisStore redisStore;

    public RedisA2aTaskStore(RedisStore redisStore) {
        this.redisStore = redisStore;
    }

    public static RedisA2aTaskStore fromRedisUrl(String redisUrl) {
        Object client = RedisClientFactory.createStandaloneClient(redisUrl);
        return new RedisA2aTaskStore(new RedisStore(client));
    }

    @Override
    public void save(Task task, boolean ignored) {
        if (task == null || task.id() == null || task.id().isBlank()) {
            throw new IllegalArgumentException("Task id is required");
        }
        try {
            redisStore.set(key(task.id()), JsonUtil.toJson(task));
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to serialize A2A task " + task.id(), e);
        }
    }

    @Override
    public Task get(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return null;
        }
        long startedAt = System.nanoTime();
        Object raw = redisStore.get(key(taskId));
        long getMs = (System.nanoTime() - startedAt) / 1_000_000L;
        if (raw == null) {
            LOG.debug("[A2A-TASKSTORE] get taskId={} hit=false get_ms={}", taskId, getMs);
            return null;
        }
        try {
            Task task = JsonUtil.fromJson(RedisKvTextUtil.decodeUtf8Text(raw), Task.class);
            LOG.debug("[A2A-TASKSTORE] get taskId={} hit=true get_ms={}", taskId, getMs);
            return task;
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to deserialize A2A task " + taskId, e);
        }
    }

    @Override
    public void delete(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return;
        }
        redisStore.delete(key(taskId));
    }

    @Override
    public ListTasksResult list(ListTasksParams params) {
        ListTasksParams effectiveParams = params != null ? params : ListTasksParams.builder().build();
        List<Task> tasks = loadAllTasks().stream()
                .filter(task -> matchesContextId(task, effectiveParams))
                .filter(task -> matchesStatus(task, effectiveParams))
                .sorted(taskComparator())
                .toList();
        int pageSize = effectiveParams.getEffectivePageSize();
        int offset = 0;
        if (effectiveParams.pageToken() != null && !effectiveParams.pageToken().isBlank()) {
            for (int index = 0; index < tasks.size(); index++) {
                if (effectiveParams.pageToken().equals(tasks.get(index).id())) {
                    offset = index + 1;
                    break;
                }
            }
        }
        int end = Math.min(offset + pageSize, tasks.size());
        List<Task> page = offset >= tasks.size() ? List.of() : tasks.subList(offset, end);
        String nextPageToken = end < tasks.size() ? page.get(page.size() - 1).id() : null;
        return new ListTasksResult(page, tasks.size(), page.size(), nextPageToken);
    }

    @Override
    public boolean isTaskActive(String taskId) {
        Task task = get(taskId);
        return task != null
                && task.status() != null
                && task.status().state() != null
                && !task.status().state().isFinal();
    }

    @Override
    public boolean isTaskFinalized(String taskId) {
        Task task = get(taskId);
        return task != null
                && task.status() != null
                && task.status().state() != null
                && task.status().state().isFinal();
    }

    private List<Task> loadAllTasks() {
        Map<String, Object> entries = redisStore.getByPrefix(KEY_PREFIX);
        List<Task> tasks = new ArrayList<>(entries.size());
        for (Object raw : entries.values()) {
            if (raw == null) {
                continue;
            }
            try {
                tasks.add(JsonUtil.fromJson(RedisKvTextUtil.decodeUtf8Text(raw), Task.class));
            } catch (JsonProcessingException e) {
                LOG.warn("Skipping invalid A2A task payload in Redis: {}", e.getMessage());
            }
        }
        return tasks;
    }

    private static boolean matchesContextId(Task task, ListTasksParams params) {
        if (params.contextId() == null || params.contextId().isBlank()) {
            return true;
        }
        return params.contextId().equals(task.contextId());
    }

    private static boolean matchesStatus(Task task, ListTasksParams params) {
        if (params.status() == null) {
            return true;
        }
        TaskStatus status = task.status();
        if (status == null || status.state() == null) {
            return false;
        }
        TaskState requested = params.status();
        return requested == status.state();
    }

    private static Comparator<Task> taskComparator() {
        return Comparator.comparing(RedisA2aTaskStore::statusTimestamp, Comparator.nullsLast(Comparator.reverseOrder()))
                .thenComparing(Task::id, Comparator.nullsLast(Comparator.reverseOrder()));
    }

    private static OffsetDateTime statusTimestamp(Task task) {
        TaskStatus status = task.status();
        if (status == null) {
            return null;
        }
        return status.timestamp();
    }

    private static String key(String taskId) {
        return KEY_PREFIX + taskId;
    }
}
