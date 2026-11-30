/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;

/**
 * JNI cancel against empty / unknown task id (no live rust context).
 */
class DuplexAsyncDelegationHandoffCancelTest {

    @Test
    void cancelUnknownTaskReturnsFalse() {
        assertFalse(DuplexAsyncDelegationHandoff.cancelTask(null));
        assertFalse(DuplexAsyncDelegationHandoff.cancelTask(""));
        assertFalse(DuplexAsyncDelegationHandoff.cancelTask("no-such-mcp-task"));
    }
}
