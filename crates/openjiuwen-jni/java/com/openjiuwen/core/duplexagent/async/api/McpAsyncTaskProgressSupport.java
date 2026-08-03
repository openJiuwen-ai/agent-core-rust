/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.core.duplexagent.react.ReactLoop;

/**
 * Thin-shell: resolve progress from rust→JNI TLS only (Java Holder/Latch removed).
 */
public final class McpAsyncTaskProgressSupport {

    private McpAsyncTaskProgressSupport() {
    }

    /**
     * Prefers the task-bound payload on {@link ReactLoop} (hydrated via JNI round context).
     */
    public static McpAsyncTaskProgressPayload resolveProgressPayload(String mcpTaskId) {
        return ReactLoop.getMcpAsyncTaskProgressPayload();
    }

    /**
     * No-op: Java Holder/Latch cleanup removed; rust owns delivery latches.
     */
    public static void afterProgressSettled(String mcpTaskId, String stage) {
    }
}
