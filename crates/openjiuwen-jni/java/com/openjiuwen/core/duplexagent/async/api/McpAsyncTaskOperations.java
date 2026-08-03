/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.common.logging.Loggers;

/**
 * Thin-shell stub: Java MCP async runner was removed; cancel/refresh need rust JNI later.
 */
public final class McpAsyncTaskOperations {

    private McpAsyncTaskOperations() {
    }

    /**
     * @return always {@code false} until rust live-task cancel JNI lands
     */
    public static boolean cancelTask(String mcpTaskId) {
        Loggers.AGENT.warning(
                "[duplex-runtime] McpAsyncTaskOperations.cancelTask stubbed (rust path); mcpTaskId={}",
                mcpTaskId);
        return false;
    }

    public static void refreshDelegationA2aTaskId(String mcpTaskId, String a2aTaskId) {
        Loggers.AGENT.debug(
                "[duplex-runtime] McpAsyncTaskOperations.refreshDelegationA2aTaskId stubbed; "
                        + "mcpTaskId={} a2aTaskId={}",
                mcpTaskId, a2aTaskId);
    }
}
