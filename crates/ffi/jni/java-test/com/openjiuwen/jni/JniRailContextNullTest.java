/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import org.junit.jupiter.api.Test;

import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * Regression tests for rail callbacks dispatched without a transcript snapshot.
 */
class JniRailContextNullTest {

    @Test
    void reactDispatchWithoutSnapshotKeepsContextNull() {
        for (String snapshot : new String[] {null, "", "null"}) {
            AtomicReference<AgentCallbackContext> seen = new AtomicReference<>();
            String result = JniReActAgent.dispatchCallbackWithWriteback(
                    (java.util.function.Consumer<AgentCallbackContext>) seen::set,
                    "{}", null, null, null, snapshot);
            assertNotNull(result);
            assertNotNull(seen.get());
            assertNull(seen.get().getContext());
        }
    }

    @Test
    void duplexDispatchWithoutSnapshotKeepsContextNull() {
        for (String snapshot : new String[] {null, "", "null"}) {
            AtomicReference<AgentCallbackContext> seen = new AtomicReference<>();
            String result = JniDuplexReActAgent.dispatchCallback(
                    (java.util.function.Consumer<AgentCallbackContext>) seen::set,
                    "{}", null, null, null, null, null, snapshot);
            assertNotNull(result);
            assertNotNull(seen.get());
            assertNull(seen.get().getContext());
        }
    }
}
