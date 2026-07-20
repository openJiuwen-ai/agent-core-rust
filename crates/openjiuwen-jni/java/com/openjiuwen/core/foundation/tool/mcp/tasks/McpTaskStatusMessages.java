/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

/**
 * Conventional {@code statusMessage} values for MCP Tasks {@code working} phase.
 * <p>
 * These strings are tool- and agent-agnostic: any MCP Tasks server (ui-agent,
 * navi-agent, batch jobs, etc.) may emit them; clients gate working progress on
 * the transition away from {@link #QUEUED}.
 * <p>
 * The protocol requires {@code status: working} at task creation even when work
 * has not started yet. Servers use {@link #QUEUED} while preparing; clients
 * should publish working progress only after the message transitions to an
 * active execution message ({@link #ACTIVE_RUNNING} or {@link #ACTIVE_RESUMED}).
 */
public final class McpTaskStatusMessages {

    /** Task accepted but execution has not started yet. */
    public static final String QUEUED =
            "任务已受理，正在准备执行环境";

    /** Task is actively executing after preparation. */
    public static final String ACTIVE_RUNNING =
            "任务正在执行中";

    /** Task resumed active execution after {@code input_required}. */
    public static final String ACTIVE_RESUMED =
            "已收到用户补充，继续执行任务";

    private McpTaskStatusMessages() {
    }

    public static boolean isQueued(String statusMessage) {
        return QUEUED.equals(statusMessage);
    }

    /**
     * Whether a {@code working} task should trigger a working progress event.
     * <p>
     * Legacy servers that omit {@link #QUEUED} continue to publish on the first
     * {@code working} observation.
     */
    public static boolean shouldPublishWorkingProgress(String statusMessage) {
        return !isQueued(statusMessage);
    }
}
