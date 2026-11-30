/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.session.AgentSessionApi;
import org.junit.jupiter.api.Test;

import java.util.Iterator;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Pure-Java coverage for rust wire JSON emitted by
 * {@link JniDuplexTaskExecutorAdapter} (no native library required).
 */
class JniDuplexTaskExecutorAdapterTest {

    @Test
    void executeAbilityEmitsRustTaggedDataFramesAndLastChunk() {
        JniDuplexTaskExecutorAdapter adapter = new JniDuplexTaskExecutorAdapter(
                StubExecutor::new,
                new ControllerConfig(),
                null,
                null);

        String taskJson = """
                {"task_id":"task-1","session_id":"session-1","task_type":"car_control","inputs":[]}
                """;
        String json = adapter.executeAbility("task-1", "session-1", taskJson);
        JsonArray chunks = JsonParser.parseString(json).getAsJsonArray();
        assertEquals(2, chunks.size());

        JsonObject first = chunks.get(0).getAsJsonObject();
        assertEquals(0, first.get("index").getAsInt());
        assertEquals(ControllerOutputChunk.CONTROLLER_OUTPUT_TYPE, first.get("type").getAsString());
        assertFalse(first.get("last_chunk").getAsBoolean());
        assertFalse(first.has("lastChunk"), "must use snake_case last_chunk for rust serde");
        assertEquals(
                ControllerOutputPayload.TASK_PROCESSING,
                first.getAsJsonObject("controller_payload").get("type").getAsString());

        JsonObject second = chunks.get(1).getAsJsonObject();
        assertTrue(second.get("last_chunk").getAsBoolean());
        assertEquals(
                EventType.TASK_COMPLETION.getValue(),
                second.getAsJsonObject("controller_payload").get("type").getAsString());
        JsonObject frame = second.getAsJsonObject("controller_payload").getAsJsonArray("data").get(0).getAsJsonObject();
        assertEquals("text", frame.get("type").getAsString());
        assertEquals("Car control done", frame.get("text").getAsString());
    }

    static final class StubExecutor extends TaskExecutor {
        StubExecutor(TaskExecutorDependencies dependencies) {
            super(dependencies);
        }

        @Override
        public Iterator<ControllerOutputChunk> executeAbility(String taskId, AgentSessionApi session) {
            return List.of(
                    new ControllerOutputChunk(
                            0,
                            new ControllerOutputPayload(ControllerOutputPayload.TASK_PROCESSING, List.of()),
                            false),
                    new ControllerOutputChunk(
                            1,
                            new ControllerOutputPayload(
                                    EventType.TASK_COMPLETION,
                                    List.of(new DataFrame.TextDataFrame("Car control done"))),
                            true)
            ).iterator();
        }

        @Override
        public PauseCheckResult canPause(String taskId, AgentSessionApi session) {
            return new PauseCheckResult(false, "n/a");
        }

        @Override
        public boolean pause(String taskId, AgentSessionApi session) {
            return false;
        }

        @Override
        public CancelCheckResult canCancel(String taskId, AgentSessionApi session) {
            return new CancelCheckResult(false, "n/a");
        }

        @Override
        public boolean cancel(String taskId, AgentSessionApi session) {
            return false;
        }
    }
}
