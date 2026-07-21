/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import java.util.Map;
import java.util.Optional;

/**
 * Helpers for tracking A2A task ids on the client side.
 */
public final class A2aClientTaskSupport {

    private A2aClientTaskSupport() {
    }

    /**
     * Returns true when the normalized event map (output of
     * {@code A2aClientSpecMapper.clientEventToMap}, or the Rust native poll's
     * wire-map form produced by {@code transformer::client_event_to_map})
     * indicates a terminal state. Mirrors Rust
     * {@code transformer::is_terminal_client_event}: a {@code task} with a
     * terminal {@code status.state}, or a {@code status_update}/
     * {@code artifact_update} whose {@code final} flag is true.
     */
    @SuppressWarnings("unchecked")
    public static boolean isTerminalClientEvent(Map<String, Object> mappedEvent) {
        if (mappedEvent == null || mappedEvent.isEmpty()) {
            return false;
        }
        Object taskNode = mappedEvent.get("task");
        if (taskNode instanceof Map<?, ?> taskMap) {
            return isTerminalTaskState((Map<String, Object>) taskMap);
        }
        Object statusUpdate = mappedEvent.get("status_update");
        if (statusUpdate instanceof Map<?, ?> statusMap) {
            Map<String, Object> su = (Map<String, Object>) statusMap;
            return Boolean.TRUE.equals(su.get("final")) || isTerminalTaskState(su);
        }
        Object artifactUpdate = mappedEvent.get("artifact_update");
        if (artifactUpdate instanceof Map<?, ?> artifactMap) {
            return Boolean.TRUE.equals(((Map<String, Object>) artifactMap).get("final"));
        }
        return false;
    }

    /**
     * True if a container map's {@code status.state} is a terminal LF SDK state
     * (SCREAMING_SNAKE; mirrors Rust {@code is_terminal_state}).
     */
    @SuppressWarnings("unchecked")
    private static boolean isTerminalTaskState(Map<String, Object> container) {
        Object status = container.get("status");
        if (!(status instanceof Map<?, ?> statusMap)) {
            return false;
        }
        Object state = ((Map<String, Object>) statusMap).get("state");
        if (state == null) {
            return false;
        }
        String s = String.valueOf(state);
        return s.equals("TASK_STATE_COMPLETED") || s.equals("TASK_STATE_FAILED")
                || s.equals("TASK_STATE_CANCELED") || s.equals("TASK_STATE_REJECTED");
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
