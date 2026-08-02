/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.progress;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;

import java.util.concurrent.TimeoutException;

/**
 * Normalizes poll-time {@code getTask} failures into user-facing messages for delegated
 * MCP async task terminal {@code failed} progress.
 */
public final class McpAsyncTaskPollFailures {

    public static final String TASK_LOST_MESSAGE = McpAsyncTaskContracts.TASK_LOST_MESSAGE;

    private McpAsyncTaskPollFailures() {
    }

    public static String resolveMessage(Throwable error) {
        if (error == null) {
            return "MCP 异步任务执行失败";
        }
        if (isTaskLost(error)) {
            return TASK_LOST_MESSAGE;
        }
        String message = firstNonBlankMessage(error);
        return message != null ? message : "MCP 异步任务执行失败";
    }

    public static boolean isTaskLost(Throwable error) {
        for (Throwable current = error; current != null; current = current.getCause()) {
            if (current instanceof TimeoutException) {
                return true;
            }
            String message = current.getMessage();
            if (message == null || message.isBlank()) {
                continue;
            }
            String lower = message.toLowerCase();
            if (lower.contains("unknown taskid")
                    || lower.contains("unknown task id")
                    || lower.contains("task not found")
                    || lower.contains("does not recognize session")
                    || lower.contains("session with server terminated")) {
                return true;
            }
            if (lower.contains("timed out") || lower.contains("timeout")) {
                return true;
            }
        }
        return false;
    }

    private static String firstNonBlankMessage(Throwable error) {
        for (Throwable current = error; current != null; current = current.getCause()) {
            String message = current.getMessage();
            if (message != null && !message.isBlank()) {
                return message.trim();
            }
        }
        return null;
    }
}
