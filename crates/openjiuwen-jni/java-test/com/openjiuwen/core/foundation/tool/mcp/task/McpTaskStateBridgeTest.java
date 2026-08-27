/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

import com.openjiuwen.core.common.schema.BridgeMappers;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Verifies rust {@code McpTaskState} serde JSON round-trips through the JNI DTO.
 */
class McpTaskStateBridgeTest {

    @Test
    void deserializesSnakeCaseWirePayloadWithPendingUserChoice() throws Exception {
        String json = """
                {
                  "task_id": "t-1",
                  "status": "completed",
                  "status_message": "done",
                  "poll_interval_ms": 500,
                  "ttl_ms": 600000,
                  "input_requests": {},
                  "final_result": {"content": [{"type": "text", "text": "ok"}]},
                  "pending_user_choice": true
                }
                """;
        McpTaskState state = BridgeMappers.SNAKE.readValue(json, McpTaskState.class);

        assertEquals("t-1", state.taskId());
        assertEquals(McpTaskStatus.COMPLETED, state.status());
        assertEquals("done", state.statusMessage());
        assertEquals(500L, state.pollIntervalMs());
        assertEquals(600000L, state.ttlMs());
        assertTrue(state.inputRequests().isEmpty());
        assertEquals(Boolean.TRUE, state.pendingUserChoice());
    }

    @Test
    void compactConstructorDefaultsPendingUserChoiceToNull() {
        McpTaskState state = new McpTaskState(
                "t-2",
                McpTaskStatus.WORKING,
                null,
                0L,
                null,
                null,
                null);

        assertEquals(1_000L, state.pollIntervalMs());
        assertTrue(state.inputRequests().isEmpty());
        assertNull(state.pendingUserChoice());
    }
}
