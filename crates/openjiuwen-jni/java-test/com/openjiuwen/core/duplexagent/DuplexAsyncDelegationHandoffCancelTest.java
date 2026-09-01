/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;

/**
 * JNI cancel against empty / unknown task id (no live rust context).
 */
class McpAsyncTaskOperationsCancelTest {

    @Test
    void cancelUnknownTaskReturnsFalse() {
        assertFalse(McpAsyncTaskOperations.cancelTask(null));
        assertFalse(McpAsyncTaskOperations.cancelTask(""));
        assertFalse(McpAsyncTaskOperations.cancelTask("no-such-mcp-task"));
    }
}
