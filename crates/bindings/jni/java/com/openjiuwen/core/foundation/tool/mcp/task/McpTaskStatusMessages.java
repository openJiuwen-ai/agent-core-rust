/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

/**
 * Conventional {@code statusMessage} values for MCP Tasks {@code working} phase.
 * <p>
 * All MCP Tasks servers share the same three messages by default. Applications may
 * override them globally via {@link #configure(String, String, String)} (e.g. at bootstrap).
 * <p>
 * Clients gate working progress on the transition away from the configured queued message.
 */
public final class McpTaskStatusMessages {

    public static final String DEFAULT_QUEUED =
            "任务已受理，正在准备执行环境";

    public static final String DEFAULT_ACTIVE_RUNNING =
            "任务正在执行中";

    public static final String DEFAULT_ACTIVE_RESUMED =
            "已收到用户补充，继续执行任务";

    private static volatile String queuedMessage = DEFAULT_QUEUED;
    private static volatile String activeRunningMessage = DEFAULT_ACTIVE_RUNNING;
    private static volatile String activeResumedMessage = DEFAULT_ACTIVE_RESUMED;

    private McpTaskStatusMessages() {
    }

    public static String queuedMessage() {
        return queuedMessage;
    }

    public static String activeRunningMessage() {
        return activeRunningMessage;
    }

    public static String activeResumedMessage() {
        return activeResumedMessage;
    }

    /**
     * Overrides the shared working-phase messages for all MCP servers.
     * Blank values are ignored so partial updates are supported.
     */
    public static void configure(String queued, String activeRunning, String activeResumed) {
        if (queued != null && !queued.isBlank()) {
            queuedMessage = queued.trim();
        }
        if (activeRunning != null && !activeRunning.isBlank()) {
            activeRunningMessage = activeRunning.trim();
        }
        if (activeResumed != null && !activeResumed.isBlank()) {
            activeResumedMessage = activeResumed.trim();
        }
    }

    /** Restores the built-in default Chinese messages. */
    public static void resetToDefaults() {
        queuedMessage = DEFAULT_QUEUED;
        activeRunningMessage = DEFAULT_ACTIVE_RUNNING;
        activeResumedMessage = DEFAULT_ACTIVE_RESUMED;
    }

    public static boolean isQueued(String statusMessage) {
        return queuedMessage.equals(statusMessage);
    }

    /**
     * Whether a {@code working} task should trigger a working progress event.
     * Legacy servers that omit the queued message continue to publish on the first observation.
     */
    public static boolean shouldPublishWorkingProgress(String statusMessage) {
        return !isQueued(statusMessage);
    }
}
