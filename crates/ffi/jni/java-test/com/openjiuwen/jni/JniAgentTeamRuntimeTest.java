/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.runner.Runner;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * L2 contract smoke for {@link JniAgentTeamRuntime}: JSON round-trip, ledger
 * state transitions, error codes, busy semantics, sweep/TTL, and listener
 * delivery.
 *
 * <p>CI-safe (no model): the team is a zero-member handoff team. It publishes to
 * {@code container_} with no subscriber and then waits for a completion that
 * never arrives (bounded by {@code message_timeout}), so the turn stays open
 * until the test cancels or releases it. Cancellation drops the runner future.
 */
class JniAgentTeamRuntimeTest {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    @BeforeAll
    static void startRunner() {
        Runner.start();
    }

    @Test
    void start_busy_cancel_status_list_open_and_errors() throws Exception {
        long handle = createBlockingTeam();
        String session = newSession("l2-main");
        try {
            // T-240: start returns accepted immediately.
            long begin = System.nanoTime();
            JsonNode started = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                    handle, session, "{\"query\":\"hello\"}"));
            long elapsedMs = (System.nanoTime() - begin) / 1_000_000L;
            assertTrue(started.path("ok").asBoolean(), started.toString());
            assertEquals("ACCEPTED", started.path("status").asText());
            String taskId = started.path("taskId").asText();
            assertFalse(taskId.isEmpty());
            assertTrue(elapsedMs < 100L, "start must not block; took " + elapsedMs + "ms");

            // T-243: ACCEPTED -> RUNNING.
            assertEquals("RUNNING", awaitStatus(taskId, "RUNNING").asText());

            // T-242: same session is busy; another session is not.
            JsonNode busy = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                    handle, session, "{\"query\":\"again\"}"));
            assertFalse(busy.path("ok").asBoolean());
            assertEquals("TEAM_BUSY", busy.path("error").path("code").asText());

            String other = newSession("l2-other");
            JsonNode second = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                    handle, other, "{\"query\":\"other\"}"));
            assertTrue(second.path("ok").asBoolean(), second.toString());

            assertListOpenFields(session, taskId);

            assertCancelFirstWins(session, taskId);

            // T-246: releaseSession cancels open turns and rejects new starts.
            JniAgentTeamRuntime.nativeReleaseSession(other);
            JniAgentTeamRuntime.nativeReleaseSession(other); // idempotent
            String secondTask = second.path("taskId").asText();
            assertEquals("CANCELLED", status(secondTask).asText());
            JsonNode rejected = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                    handle, other, "{\"query\":\"after-release\"}"));
            assertEquals("LAT_SESSION_RELEASED",
                    rejected.path("error").path("code").asText());

            assertErrorCodes(handle, session);
        } finally {
            JniAgentTeamRuntime.nativeReleaseSession(session);
            JniMultiAgent.nativeDestroy(handle);
        }
    }

    /** T-245：listOpen 只返回未完成任务，且字段完整。 */
    private static void assertListOpenFields(String session, String taskId) throws Exception {
        JsonNode open = MAPPER.readTree(JniAgentTeamRuntime.nativeListOpen(session));
        assertTrue(open.path("ok").asBoolean());
        assertEquals(1, open.path("tasks").size(), open.toString());
        JsonNode entry = open.path("tasks").get(0);
        assertEquals(taskId, entry.path("taskId").asText());
        assertEquals(session, entry.path("sessionId").asText());
        assertFalse(entry.path("teamId").asText().isEmpty());
        assertEquals("RUNNING", entry.path("status").asText());
        assertTrue(entry.path("startedAtMs").asLong() > 0L);
    }

    /** T-244：取消先到先得且幂等；终态任务再取消不会复活。 */
    private static void assertCancelFirstWins(String session, String taskId) throws Exception {
        assertTrue(JniAgentTeamRuntime.nativeCancel(taskId));
        assertFalse(JniAgentTeamRuntime.nativeCancel(taskId), "second cancel must lose");
        assertEquals("CANCELLED", status(taskId).asText());
        assertEquals(0, MAPPER.readTree(
                JniAgentTeamRuntime.nativeListOpen(session)).path("tasks").size());
        assertFalse(JniAgentTeamRuntime.nativeCancel(taskId));
    }

    /** T-250 / T-241：未知 task、非法 handle、畸形 JSON 各自报明确错误码。 */
    private static void assertErrorCodes(long handle, String session) throws Exception {
        JsonNode missing = MAPPER.readTree(JniAgentTeamRuntime.nativeStatus("team_missing"));
        assertEquals("LAT_TEAM_NOT_FOUND", missing.path("error").path("code").asText());
        JsonNode badHandle = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                0L, newSession("l2-bad-handle"), "{}"));
        assertEquals("TEAM_INVALID_REQUEST", badHandle.path("error").path("code").asText());
        JsonNode malformed = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                handle, session, "not-json"));
        assertFalse(malformed.path("ok").asBoolean());
        assertEquals("TEAM_INVALID_REQUEST", malformed.path("error").path("code").asText());
    }


    @Test
    void sweep_converges_the_ledger() throws Exception {
        long handle = createBlockingTeam();
        String session = newSession("l2-sweep");
        try {
            String taskId = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                    handle, session, "{}")).path("taskId").asText();
            assertTrue(JniAgentTeamRuntime.nativeCancel(taskId));

            // T-247: terminal TTL expiry converges through nativeSweep.
            int changed = JniAgentTeamRuntime.nativeSweep(
                    System.currentTimeMillis() + 11L * 60L * 1000L);
            assertTrue(changed >= 1, "sweep must remove the expired terminal turn");
            JsonNode missing = MAPPER.readTree(
                    JniAgentTeamRuntime.nativeStatus(taskId));
            assertEquals("LAT_TEAM_NOT_FOUND",
                    missing.path("error").path("code").asText());
        } finally {
            JniAgentTeamRuntime.nativeReleaseSession(session);
            JniMultiAgent.nativeDestroy(handle);
        }
    }

    @Test
    void listener_receives_events_in_order() throws Exception {
        BlockingQueue<String> events = new LinkedBlockingQueue<>();
        long handle = createBlockingTeam();
        String session = newSession("l2-events");
        try {
            // T-248: listener is optional; installing one must not affect core.
            JniAgentTeamRuntime.setListener(events::add);
            String taskId = MAPPER.readTree(JniAgentTeamRuntime.nativeStart(
                    handle, session, "{\"query\":\"events\"}")).path("taskId").asText();

            // T-249: STARTED -> ... -> CANCELLED, one event per transition.
            JsonNode started = nextEvent(events);
            assertEquals("TEAM_STARTED", started.path("type").asText());
            assertEquals(taskId, started.path("taskId").asText());
            assertEquals(session, started.path("sessionId").asText());
            assertEquals(1, started.path("apiVersion").asInt());

            assertTrue(JniAgentTeamRuntime.nativeCancel(taskId));
            JsonNode cancelled = nextEvent(events);
            assertEquals("TEAM_CANCELLED", cancelled.path("type").asText());
            assertEquals(taskId, cancelled.path("taskId").asText());
            assertEquals("explicit", cancelled.path("payload").path("reason").asText());

            assertNull(events.poll(200L, TimeUnit.MILLISECONDS),
                    "a cancelled turn must not emit TEAM_MERGED");
        } finally {
            JniAgentTeamRuntime.setListener(null);
            JniAgentTeamRuntime.nativeReleaseSession(session);
            JniMultiAgent.nativeDestroy(handle);
        }
    }

    private static JsonNode nextEvent(BlockingQueue<String> events) throws Exception {
        String json = events.poll(5L, TimeUnit.SECONDS);
        assertNotNull(json, "timed out waiting for a team event");
        return MAPPER.readTree(json);
    }

    private static JsonNode status(String taskId) throws Exception {
        JsonNode root = MAPPER.readTree(JniAgentTeamRuntime.nativeStatus(taskId));
        assertTrue(root.path("ok").asBoolean(), root.toString());
        return root.path("status");
    }

    private static JsonNode awaitStatus(String taskId, String expected) throws Exception {
        long deadline = System.currentTimeMillis() + 5_000L;
        JsonNode last = null;
        while (System.currentTimeMillis() < deadline) {
            last = status(taskId);
            if (expected.equals(last.asText())) {
                return last;
            }
            Thread.sleep(10L);
        }
        throw new AssertionError(
                "task " + taskId + " never reached " + expected + ", last=" + last);
    }

    private static String newSession(String prefix) {
        return prefix + "-" + UUID.randomUUID().toString().substring(0, 8);
    }

    /**
     * Zero-member handoff team: publishes a request nobody subscribes to and
     * waits (up to 300s) for a completion, so the turn stays open until the test
     * cancels/releases it.
     */
    private static long createBlockingTeam() throws Exception {
        JsonNode created = MAPPER.readTree(JniMultiAgent.nativeCreate(
                "{\"apiVersion\":1,\"kind\":\"handoff\","
                        + "\"card\":{\"id\":\"async-team\",\"name\":\"async-team\","
                        + "\"description\":\"async-team\"},"
                        + "\"config\":{\"message_timeout\":300}}"));
        assertTrue("ok".equals(created.path("result_type").asText()),
                created.toString());
        long handle = created.path("handle").asLong();
        assertTrue(handle > 0L);
        return handle;
    }
}
