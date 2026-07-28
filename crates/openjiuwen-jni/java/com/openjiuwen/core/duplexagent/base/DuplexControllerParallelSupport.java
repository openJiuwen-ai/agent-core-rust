/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;

/**
 * Parallel same-session streaming helpers for {@link com.openjiuwen.core.duplexagent.DuplexController}.
 */
public final class DuplexControllerParallelSupport {

    public static final String STREAM_TASK_ID_METADATA_KEY = "stream_task_id";
    public static final String TASK_ID_METADATA_KEY = "task_id";

    private DuplexControllerParallelSupport() {
    }

    public static String resolveStreamTaskId(Event event) {
        if (event == null || event.getMetadata() == null) {
            return null;
        }
        Object taskId = event.getMetadata().get(STREAM_TASK_ID_METADATA_KEY);
        return taskId != null ? taskId.toString() : null;
    }

    public static void bindStreamTaskWriter(AgentSessionApi session, String streamTaskId) {
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.bindStreamTaskWriter(streamTaskId);
        }
    }

    public static void unbindStreamTaskWriter(AgentSessionApi session, String streamTaskId) {
        if (streamTaskId != null && session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.unbindTaskWriter(streamTaskId);
        }
    }

    public static void writeStreamForTask(AgentSessionApi session, String taskId, Object data) {
        if (taskId != null && session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.writeStreamForTask(taskId, data);
            return;
        }
        session.writeStream(data);
    }

    public static void setCurrentTask(AgentSessionApi session, String taskId) {
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.setCurrentTask(taskId);
        }
    }

    public static void clearCurrentTask(AgentSessionApi session) {
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            taskSession.clearCurrentTask();
        }
    }

    public static void stampTaskId(ControllerOutputChunk chunk, String taskId) {
        if (chunk.getControllerPayload() == null) {
            return;
        }
        java.util.Map<String, Object> metadata = chunk.getControllerPayload().getMetadata();
        if (metadata == null) {
            metadata = new java.util.HashMap<>();
            chunk.getControllerPayload().setMetadata(metadata);
        }
        metadata.put(TASK_ID_METADATA_KEY, taskId);
    }

    public static boolean shouldSuppressStreamChunk(ControllerOutputChunk chunk, boolean parallel) {
        return parallel
                && chunk.getControllerPayload() != null
                && ControllerOutputPayload.ALL_TASKS_PROCESSED.equals(chunk.getControllerPayload().getType());
    }

    public static boolean shouldEndControllerStream(
            ControllerOutputChunk chunk,
            String streamTaskId,
            boolean parallel) {
        if (chunk.getControllerPayload() == null || chunk.getControllerPayload().getType() == null) {
            return false;
        }
        if (!parallel) {
            return ControllerOutputPayload.ALL_TASKS_PROCESSED.equals(chunk.getControllerPayload().getType());
        }
        if (streamTaskId == null) {
            return false;
        }
        String type = chunk.getControllerPayload().getType();
        if (!EventType.TASK_COMPLETION.getValue().equals(type)
                && !EventType.TASK_FAILED.getValue().equals(type)
                && !EventType.TASK_INTERACTION.getValue().equals(type)) {
            return false;
        }
        return streamTaskId.equals(extractChunkTaskId(chunk));
    }

    public static String extractChunkTaskId(ControllerOutputChunk chunk) {
        if (chunk.getControllerPayload() == null || chunk.getControllerPayload().getMetadata() == null) {
            return null;
        }
        Object taskId = chunk.getControllerPayload().getMetadata().get(TASK_ID_METADATA_KEY);
        return taskId != null ? taskId.toString() : null;
    }
}
