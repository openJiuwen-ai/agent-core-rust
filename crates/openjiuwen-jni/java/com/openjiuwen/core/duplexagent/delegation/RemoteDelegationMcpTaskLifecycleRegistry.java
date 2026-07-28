/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import java.util.concurrent.ConcurrentHashMap;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

/**
 * Tracks terminal MCP task ids for remote delegation progress so stale
 * {@code working} notifications can be dropped after {@code cancelled} /
 * {@code completed}.
 */
public final class RemoteDelegationMcpTaskLifecycleRegistry {

    private static final ConcurrentHashMap<String, String> TERMINAL_STAGES = new ConcurrentHashMap<>();

    private RemoteDelegationMcpTaskLifecycleRegistry() {
    }

    public static void markTerminal(String mcpTaskId, String stage) {
        if (mcpTaskId == null || mcpTaskId.isBlank() || stage == null || stage.isBlank()) {
            return;
        }
        if (!isTerminalStage(stage)) {
            return;
        }
        TERMINAL_STAGES.put(mcpTaskId, stage);
    }

    public static boolean isTerminal(String mcpTaskId) {
        return mcpTaskId != null && !mcpTaskId.isBlank() && TERMINAL_STAGES.containsKey(mcpTaskId);
    }

    public static boolean shouldSuppressWorking(String mcpTaskId) {
        return isTerminal(mcpTaskId);
    }

    public static void clear(String mcpTaskId) {
        if (mcpTaskId != null && !mcpTaskId.isBlank()) {
            TERMINAL_STAGES.remove(mcpTaskId);
        }
    }

    private static boolean isTerminalStage(String stage) {
        return RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(stage)
                || RemoteDelegationProgressPayload.STAGE_COMPLETED.equalsIgnoreCase(stage)
                || RemoteDelegationProgressPayload.STAGE_FAILED.equalsIgnoreCase(stage);
    }
}
