/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.multiagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.runner.Runner;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * L3 contract smoke for the {@link AgentTeamRuntime} facade: typed handle/status
 * mapping, listOpen, cancel, listener thread model, error mapping, and close.
 *
 * <p>CI-safe (no model): the team is a zero-member handoff team whose turn
 * stays open until cancelled (see {@code JniAgentTeamRuntimeTest}).
 */
class AgentTeamRuntimeTest {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    @BeforeAll
    static void startRunner() {
        Runner.start();
    }

    @Test
    void facade_maps_status_listener_and_errors() throws Exception {
        try (MultiAgentTeam team = createTeam()) {
            AgentTeamRuntime runtime = AgentTeamRuntime.attach(team.handle());
            BlockingQueue<String> events = new LinkedBlockingQueue<>();
            runtime.setListener(eventJson -> {
                listenerThread.set(Thread.currentThread());
                events.add(eventJson);
            });

            String session = newSession("l3-main");
            long begin = System.nanoTime();
            AgentTeamHandle handle = runtime.start(session, "{\"query\":\"hi\"}");
            long elapsedMs = (System.nanoTime() - begin) / 1_000_000L;
            assertNotNull(handle.taskId());
            assertFalse(handle.taskId().isEmpty());
            // T-260: the start call returns immediately.
            assertEquals(AgentTeamStatus.ACCEPTED, handle.status());
            assertTrue(elapsedMs < 100L, "start must not block; took " + elapsedMs + "ms");

            // T-263: events arrive on the daemon dispatch thread, not the caller.
            String eventJson = events.poll(5L, TimeUnit.SECONDS);
            assertNotNull(eventJson, "listener must receive TEAM_STARTED");
            assertEquals("TEAM_STARTED", MAPPER.readTree(eventJson).path("type").asText());
            assertEquals("agent-team-events", listenerThread.get().getName());
            assertNotEquals(Thread.currentThread().getName(), listenerThread.get().getName());

            // T-261: status/listOpen mapping.
            assertEquals(AgentTeamStatus.RUNNING,
                    awaitStatus(runtime, handle.taskId(), AgentTeamStatus.RUNNING));
            List<AgentTeamSnapshot> open = runtime.listOpen(session);
            assertEquals(1, open.size(), open.toString());
            assertEquals(handle.taskId(), open.get(0).taskId());
            assertEquals(session, open.get(0).sessionId());
            assertEquals(AgentTeamStatus.RUNNING, open.get(0).status());
            assertTrue(open.get(0).startedAtMs() > 0L);
            assertNull(open.get(0).deadlineMs());

            // T-264: busy maps to MultiAgentException carrying TEAM_BUSY.
            MultiAgentException busy = assertThrows(MultiAgentException.class,
                    () -> runtime.start(session, "{\"query\":\"again\"}"));
            assertEquals("TEAM_BUSY", busy.status());

            // T-262: cancel is consistent between native and facade.
            assertTrue(runtime.cancel(handle.taskId()));
            assertFalse(runtime.cancel(handle.taskId()));
            assertEquals(AgentTeamStatus.CANCELLED, runtime.status(handle.taskId()));
            assertTrue(runtime.listOpen(session).isEmpty());

            // Unknown task maps to LAT_TEAM_NOT_FOUND.
            MultiAgentException missing = assertThrows(MultiAgentException.class,
                    () -> runtime.status("team_missing"));
            assertEquals("LAT_TEAM_NOT_FOUND", missing.status());

            runtime.releaseSession(session);
            MultiAgentException released = assertThrows(MultiAgentException.class,
                    () -> runtime.start(session, "{}"));
            assertEquals("LAT_SESSION_RELEASED", released.status());

            // T-265: close clears the listener and rejects further calls.
            runtime.close();
            runtime.close(); // idempotent
            assertNull(com.openjiuwen.jni.JniAgentTeamRuntime.getListener());
            assertThrows(IllegalStateException.class,
                    () -> runtime.start(newSession("l3-closed"), "{}"));
        }
    }

    @Test
    void listener_exception_does_not_break_dispatch() throws Exception {
        try (MultiAgentTeam team = createTeam()) {
            AgentTeamRuntime runtime = AgentTeamRuntime.attach(team.handle());
            BlockingQueue<String> afterFailure = new LinkedBlockingQueue<>();
            runtime.setListener(eventJson -> {
                afterFailure.add("seen");
                if (eventJson.contains("TEAM_STARTED")) {
                    throw new IllegalStateException("broken listener");
                }
            });

            String session = newSession("l3-broken");
            AgentTeamHandle handle = runtime.start(session, "{}");
            assertNotNull(afterFailure.poll(5L, TimeUnit.SECONDS));
            // The thrown listener error is swallowed; the turn is still live and
            // cancellable, and a later event still reaches the listener.
            assertEquals(AgentTeamStatus.RUNNING,
                    awaitStatus(runtime, handle.taskId(), AgentTeamStatus.RUNNING));
            assertTrue(runtime.cancel(handle.taskId()));
            assertNotNull(afterFailure.poll(5L, TimeUnit.SECONDS));
            runtime.releaseSession(session);
            runtime.close();
        }
    }

    private static AgentTeamStatus awaitStatus(AgentTeamRuntime runtime, String taskId,
                                               AgentTeamStatus expected) throws Exception {
        long deadline = System.currentTimeMillis() + 5_000L;
        AgentTeamStatus last = null;
        while (System.currentTimeMillis() < deadline) {
            last = runtime.status(taskId);
            if (last == expected) {
                return last;
            }
            Thread.sleep(10L);
        }
        throw new AssertionError("task " + taskId + " never reached " + expected + ", last=" + last);
    }

    private static final AtomicReference<Thread> listenerThread = new AtomicReference<>();

    private static String newSession(String prefix) {
        return prefix + "-" + UUID.randomUUID().toString().substring(0, 8);
    }

    private static MultiAgentTeam createTeam() {
        return MultiAgentTeam.create(
                "{\"apiVersion\":1,\"kind\":\"handoff\","
                        + "\"card\":{\"id\":\"async-team\",\"name\":\"async-team\","
                        + "\"description\":\"async-team\"},"
                        + "\"config\":{\"message_timeout\":300}}");
    }
}
