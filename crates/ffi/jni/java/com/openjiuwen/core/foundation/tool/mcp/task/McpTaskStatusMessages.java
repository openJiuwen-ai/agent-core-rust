/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

/**
 * Conventional {@code statusMessage} values for MCP Tasks {@code working} phase.
 * <p>
 * 静态配置仅供静态助手使用。双工客户端按各自的不可变策略判定进度。
 */
public final class McpTaskStatusMessages {

    public static final String DEFAULT_QUEUED =
            "QUEUED";

    public static final String DEFAULT_ACTIVE_RUNNING =
            "ACTIVE_RUNNING";

    public static final String DEFAULT_ACTIVE_RESUMED =
            "ACTIVE_RESUMED";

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
     * 更新静态助手的状态消息。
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

    /** 恢复内置状态标识。 */
    public static void resetToDefaults() {
        queuedMessage = DEFAULT_QUEUED;
        activeRunningMessage = DEFAULT_ACTIVE_RUNNING;
        activeResumedMessage = DEFAULT_ACTIVE_RESUMED;
    }

    public static boolean isQueued(String statusMessage) {
        return statusMessage != null && queuedMessage.equalsIgnoreCase(statusMessage.strip());
    }

    /**
     * Whether a {@code working} task should trigger a working progress event.
     * Legacy servers that omit the queued message continue to publish on the first observation.
     */
    public static boolean shouldPublishWorkingProgress(String statusMessage) {
        return !isQueued(statusMessage);
    }
}
