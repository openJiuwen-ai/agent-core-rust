/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * Regression test for {@link AgentRail} static initialization.
 *
 * <p>The class initializer used to wrap an {@link java.util.EnumMap} with
 * {@code Collections.unmodifiableMap} and then populate it, which threw
 * {@link UnsupportedOperationException} on first use of {@link AgentRail}.</p>
 */
class AgentRailInitTest {

    @Test
    @SuppressWarnings("unchecked")
    void classInitializationCompletesAndMapIsReadOnly() throws Exception {
        Class<?> agentRail = Class.forName("com.openjiuwen.core.singleagent.rail.AgentRail");
        assertNotNull(agentRail);

        Map<AgentCallbackEvent, String> eventMethodMap =
                (Map<AgentCallbackEvent, String>) agentRail.getField("EVENT_METHOD_MAP").get(null);
        assertEquals(8, eventMethodMap.size());
        assertEquals("beforeInvoke", eventMethodMap.get(AgentCallbackEvent.BEFORE_INVOKE));

        assertThrows(UnsupportedOperationException.class,
                () -> eventMethodMap.put(AgentCallbackEvent.BEFORE_INVOKE, "mutated"));
    }
}
