/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.jni.JniMcpAsyncTaskOps;

/**
 * Thin-shell facade over rust {@code McpAsyncTaskContext} live-registry ops via JNI.
 */
public final class McpAsyncTaskOperations {

    private McpAsyncTaskOperations() {
    }

    /**
     * @return {@code true} when a live rust context was found and cancelled
     */
    public static boolean cancelTask(String mcpTaskId) {
        if (mcpTaskId == null || mcpTaskId.isBlank()) {
            return false;
        }
        try {
            boolean cancelled = JniMcpAsyncTaskOps.cancelTask(mcpTaskId);
            Loggers.AGENT.info(
                    "[duplex-runtime] runtime=rust op=McpAsyncTaskOperations.cancelTask "
                            + "mcpTaskId={} cancelled={}",
                    mcpTaskId, cancelled);
            return cancelled;
        } catch (UnsatisfiedLinkError | ExceptionInInitializerError e) {
            Loggers.AGENT.warning(
                    "[duplex-runtime] McpAsyncTaskOperations.cancelTask JNI unavailable: {}",
                    e.toString());
            return false;
        }
    }

    public static void refreshDelegationA2aTaskId(String mcpTaskId, String a2aTaskId) {
        if (mcpTaskId == null || mcpTaskId.isBlank()) {
            return;
        }
        try {
            JniMcpAsyncTaskOps.refreshDelegationA2aTaskId(mcpTaskId, a2aTaskId);
        } catch (UnsatisfiedLinkError | ExceptionInInitializerError e) {
            Loggers.AGENT.warning(
                    "[duplex-runtime] McpAsyncTaskOperations.refreshDelegationA2aTaskId "
                            + "JNI unavailable: {}",
                    e.toString());
        }
    }
}
