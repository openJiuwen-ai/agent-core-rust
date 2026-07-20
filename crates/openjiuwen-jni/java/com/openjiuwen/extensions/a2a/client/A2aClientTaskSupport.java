/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import org.a2aproject.sdk.client.ClientEvent;
import org.a2aproject.sdk.client.TaskEvent;
import org.a2aproject.sdk.client.TaskUpdateEvent;
import org.a2aproject.sdk.spec.Task;
import org.a2aproject.sdk.spec.TaskStatusUpdateEvent;

import java.util.Map;
import java.util.Optional;

/**
 * Helpers for tracking A2A task ids on the client side.
 */
public final class A2aClientTaskSupport {

    private A2aClientTaskSupport() {
    }

    /**
     * Returns true when the SDK event indicates the remote task reached a terminal state.
     */
    public static boolean isTerminalClientEvent(ClientEvent event) {
        if (event instanceof TaskUpdateEvent taskUpdateEvent) {
            if (taskUpdateEvent.getUpdateEvent() instanceof TaskStatusUpdateEvent statusUpdate
                    && statusUpdate.isFinal()) {
                return true;
            }
            return isTerminalTask(taskUpdateEvent.getTask());
        }
        if (event instanceof TaskEvent taskEvent) {
            return isTerminalTask(taskEvent.getTask());
        }
        return false;
    }

    public static boolean isTerminalTask(Task task) {
        return task != null
                && task.status() != null
                && task.status().state() != null
                && task.status().state().isFinal();
    }

    public static Optional<String> extractTaskId(ClientEvent event) {
        if (event instanceof TaskUpdateEvent taskUpdateEvent) {
            Task task = taskUpdateEvent.getTask();
            if (task != null && task.id() != null && !task.id().isBlank()) {
                return Optional.of(task.id());
            }
        }
        if (event instanceof TaskEvent taskEvent) {
            Task task = taskEvent.getTask();
            if (task != null && task.id() != null && !task.id().isBlank()) {
                return Optional.of(task.id());
            }
        }
        return Optional.empty();
    }

    @SuppressWarnings("unchecked")
    public static Optional<String> extractTaskId(Map<String, Object> mappedEvent) {
        if (mappedEvent == null || mappedEvent.isEmpty()) {
            return Optional.empty();
        }
        Object taskNode = mappedEvent.get("task");
        if (taskNode instanceof Map<?, ?> taskMap) {
            Optional<String> fromTask = stringField((Map<String, Object>) taskMap, "id", "task_id");
            if (fromTask.isPresent()) {
                return fromTask;
            }
        }
        Object statusUpdate = mappedEvent.get("status_update");
        if (statusUpdate instanceof Map<?, ?> statusMap) {
            Optional<String> fromStatus = stringField((Map<String, Object>) statusMap, "task_id");
            if (fromStatus.isPresent()) {
                return fromStatus;
            }
        }
        Object artifactUpdate = mappedEvent.get("artifact_update");
        if (artifactUpdate instanceof Map<?, ?> artifactMap) {
            return stringField((Map<String, Object>) artifactMap, "task_id");
        }
        return Optional.empty();
    }

    /** Top-level key of a mapped client event, for timing logs. */
    public static String describeMappedEventKind(Map<String, Object> mappedEvent) {
        if (mappedEvent == null || mappedEvent.isEmpty()) {
            return "empty";
        }
        if (mappedEvent.containsKey("task")) {
            return "task";
        }
        if (mappedEvent.containsKey("status_update")) {
            return "status_update";
        }
        if (mappedEvent.containsKey("artifact_update")) {
            return "artifact_update";
        }
        if (mappedEvent.containsKey("artifact")) {
            return "artifact";
        }
        return mappedEvent.keySet().iterator().next();
    }

    private static Optional<String> stringField(Map<String, Object> map, String... keys) {
        for (String key : keys) {
            Object value = map.get(key);
            if (value != null) {
                String text = String.valueOf(value);
                if (!text.isBlank()) {
                    return Optional.of(text);
                }
            }
        }
        return Optional.empty();
    }
}
