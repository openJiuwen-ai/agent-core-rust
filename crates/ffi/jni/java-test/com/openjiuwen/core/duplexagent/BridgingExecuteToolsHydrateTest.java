/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.singleagent.AbilityManager;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * Pure-Java coverage for Bridging {@code executeTools} response hydration.
 */
class BridgingExecuteToolsHydrateTest {

    @Test
    void hydratesResultAndToolMessage() {
        String json = """
                [{"result":{"ok":true},"tool_message":{"role":"tool","content":"done","tool_call_id":"c1"}}]
                """;
        List<AbilityManager.ToolExecutionEntry> entries =
                com.openjiuwen.core.duplexagent.DuplexAbilityManager.hydrateToolExecutionEntries(json);
        assertNotNull(entries);
        assertEquals(1, entries.size());
        assertEquals(true, ((java.util.Map<?, ?>) entries.get(0).result()).get("ok"));
        ToolMessage tm = entries.get(0).toolMessage();
        assertNotNull(tm);
        assertEquals("c1", tm.getToolCallId());
    }

    @Test
    void rejectsErrorEnvelope() {
        assertNull(com.openjiuwen.core.duplexagent.DuplexAbilityManager.hydrateToolExecutionEntries(
                "{\"result_type\":\"error\",\"message\":\"boom\",\"code\":1}"));
    }
}
