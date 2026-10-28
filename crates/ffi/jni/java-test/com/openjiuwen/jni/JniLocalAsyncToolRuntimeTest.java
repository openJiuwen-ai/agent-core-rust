/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;

import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * L2 contract smoke for {@link JniLocalAsyncToolRuntime}: JSON round-trip,
 * state transitions, error codes, and listener delivery. CI-safe (no model).
 */
class JniLocalAsyncToolRuntimeTest {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    @Test
    void lifecycle_status_errors_and_events_round_trip() throws Exception {
        BlockingQueue<String> events = new LinkedBlockingQueue<>();
        JniLocalAsyncToolRuntime.setListener(events::add);
        try {
            // start → STARTED
            JsonNode started = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"apiVersion\":1,\"sessionId\":\"jni-s1\","
                            + "\"agentId\":\"system-local\",\"callId\":\"c1\","
                            + "\"toolName\":\"carControlAgent\",\"uaTurnSeq\":1,"
                            + "\"deadlineMs\":60000,"
                            + "\"payload\":{}}"));
            assertTrue(started.path("ok").asBoolean(), started.toString());
            String taskId = started.path("taskId").asText();
            assertFalse(taskId.isEmpty());
            assertEquals("STARTED", started.path("status").asText());

            // markRunning → RUNNING, progress emits an event
            JsonNode running = MAPPER.readTree(
                    JniLocalAsyncToolRuntime.nativeMarkRunning(taskId));
            assertEquals("RUNNING", running.path("status").asText());
            JniLocalAsyncToolRuntime.nativeProgress(
                    "{\"apiVersion\":1,\"taskId\":\"" + taskId
                            + "\",\"stage\":\"working\",\"message\":\"正在执行\",\"seq\":1}");
            JsonNode progress = nextEvent(events);
            assertEquals("PROGRESS", progress.path("type").asText());
            assertEquals(taskId, progress.path("taskId").asText());
            assertEquals("jni-s1", progress.path("sessionId").asText());
            assertEquals("working", progress.path("payload").path("stage").asText());

            // complete → COMPLETED + event
            JsonNode completed = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeComplete(
                    "{\"apiVersion\":1,\"taskId\":\"" + taskId
                            + "\",\"result\":{\"output\":\"24C\"},\"resultType\":\"answer\"}"));
            assertEquals("COMPLETED", completed.path("status").asText());
            JsonNode completedEvent = nextEvent(events);
            assertEquals("COMPLETED", completedEvent.path("type").asText());
            assertEquals("24C",
                    completedEvent.path("payload").path("result").path("output").asText());

            // duplicate complete → LAT_ALREADY_TERMINAL, no extra event
            JsonNode duplicate = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeComplete(
                    "{\"taskId\":\"" + taskId + "\",\"result\":{}}"));
            assertFalse(duplicate.path("ok").asBoolean());
            assertEquals("LAT_ALREADY_TERMINAL",
                    duplicate.path("error").path("code").asText());
            assertNull(events.poll(200, TimeUnit.MILLISECONDS));

            // cancel → CANCELLED; late complete → LATE, events in order
            String lateTaskId = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"sessionId\":\"jni-s1\",\"callId\":\"c2\","
                            + "\"toolName\":\"carControlAgent\"}"))
                    .path("taskId").asText();
            assertTrue(JniLocalAsyncToolRuntime.nativeCancel(lateTaskId));
            assertFalse(JniLocalAsyncToolRuntime.nativeCancel(lateTaskId),
                    "second cancel must lose");
            assertTrue(JniLocalAsyncToolRuntime.nativeIsCancelled(lateTaskId));
            JsonNode late = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeComplete(
                    "{\"taskId\":\"" + lateTaskId + "\",\"result\":{\"output\":\"late\"}}"));
            assertEquals("LATE", late.path("status").asText());

            JsonNode cancelled = nextEvent(events);
            assertEquals("CANCELLED", cancelled.path("type").asText());
            assertEquals("Explicit", cancelled.path("payload").path("reason").asText());
            JsonNode lateEvent = nextEvent(events);
            assertEquals("LATE", lateEvent.path("type").asText());
            assertEquals(lateTaskId, lateEvent.path("taskId").asText());

            // listOpen / cancelBySession
            String openTaskId = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"sessionId\":\"jni-s1\",\"callId\":\"c3\","
                            + "\"toolName\":\"carControlAgent\"}"))
                    .path("taskId").asText();
            JsonNode open = MAPPER.readTree(
                    JniLocalAsyncToolRuntime.nativeListOpen("jni-s1"));
            assertEquals(1, open.size(), open.toString());
            assertEquals(openTaskId, open.get(0).path("taskId").asText());
            assertEquals("STARTED", open.get(0).path("status").asText());
            assertEquals(1, JniLocalAsyncToolRuntime.nativeCancelBySession("jni-s1"));
            assertEquals(0, MAPPER.readTree(
                    JniLocalAsyncToolRuntime.nativeListOpen("jni-s1")).size());
            JsonNode sessionCancel = nextEvent(events);
            assertEquals("CANCELLED", sessionCancel.path("type").asText());
            assertEquals("session", sessionCancel.path("payload").path("scope").asText());

            // deadline + nativeSweep → FAILED(LAT_TIMEOUT) event
            String deadlineTaskId = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"sessionId\":\"jni-sweep\",\"callId\":\"c1\","
                            + "\"toolName\":\"carControlAgent\",\"deadlineMs\":1}"))
                    .path("taskId").asText();
            Thread.sleep(5L);
            assertTrue(JniLocalAsyncToolRuntime.nativeSweep(System.currentTimeMillis()) >= 1);
            assertEquals("FAILED", JniLocalAsyncToolRuntime.status(deadlineTaskId).name());
            JsonNode timeoutEvent = nextEvent(events);
            assertEquals("FAILED", timeoutEvent.path("type").asText());
            assertEquals("LAT_TIMEOUT",
                    timeoutEvent.path("payload").path("code").asText());

            // status / unknown task
            assertEquals("CANCELLED",
                    JniLocalAsyncToolRuntime.status(openTaskId).name());
            JsonNode missing = MAPPER.readTree(
                    JniLocalAsyncToolRuntime.nativeStatus("lat_missing"));
            assertEquals("LAT_NOT_FOUND", missing.path("error").path("code").asText());

            // cancelByCallId
            String callIdTaskId = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"sessionId\":\"jni-s1\",\"callId\":\"c-callid\","
                            + "\"toolName\":\"carControlAgent\"}"))
                    .path("taskId").asText();
            assertTrue(JniLocalAsyncToolRuntime.nativeCancelByCallId("jni-s1", "c-callid"));
            assertFalse(JniLocalAsyncToolRuntime.nativeCancelByCallId("jni-s1", "missing"));
            assertEquals("CANCELLED",
                    JniLocalAsyncToolRuntime.status(callIdTaskId).name());

            // releaseSession → listOpen empty, new start rejected
            JniLocalAsyncToolRuntime.nativeReleaseSession("jni-s1");
            assertEquals(0, MAPPER.readTree(
                    JniLocalAsyncToolRuntime.nativeListOpen("jni-s1")).size());
            JsonNode rejected = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"sessionId\":\"jni-s1\",\"callId\":\"c4\","
                            + "\"toolName\":\"carControlAgent\"}"));
            assertEquals("LAT_SESSION_RELEASED",
                    rejected.path("error").path("code").asText());

            // malformed JSON / unsupported api version
            JsonNode malformed = MAPPER.readTree(
                    JniLocalAsyncToolRuntime.nativeStart("not-json"));
            assertEquals("LAT_INVALID_REQUEST",
                    malformed.path("error").path("code").asText());
            JsonNode badVersion = MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                    "{\"apiVersion\":99,\"sessionId\":\"jni-s2\",\"callId\":\"c1\","
                            + "\"toolName\":\"carControlAgent\"}"));
            assertEquals("LAT_UNSUPPORTED_API_VERSION",
                    badVersion.path("error").path("code").asText());
        } finally {
            JniLocalAsyncToolRuntime.setListener(null);
        }
    }

    @Test
    void merge_group_emits_one_merged_event() throws Exception {
        BlockingQueue<String> events = new LinkedBlockingQueue<>();
        JniLocalAsyncToolRuntime.setListener(events::add);
        try {
            String session = "jni-merge";
            String first = startWithGroup(session, "m1", "turn-m");
            String second = startWithGroup(session, "m2", "turn-m");
            JniLocalAsyncToolRuntime.nativeMarkRunning(first);
            JniLocalAsyncToolRuntime.nativeMarkRunning(second);
            JniLocalAsyncToolRuntime.nativeComplete(
                    "{\"taskId\":\"" + first + "\",\"result\":{\"output\":\"A\"}}");
            JniLocalAsyncToolRuntime.nativeComplete(
                    "{\"taskId\":\"" + second + "\",\"result\":{\"output\":\"B\"}}");

            JsonNode merged = nextEventOfType(events, "MERGED");
            assertNotNull(merged, "one MERGED event expected");
            assertEquals(2, merged.path("payload").path("mergedResult")
                    .path("merged").size());
            assertEquals("m2", merged.path("leaderCallId").asText());
            assertEquals("turn-m", merged.path("mergeGroupId").asText());
            assertFalse(merged.path("payload").path("timedOut").asBoolean());
            assertNull(events.poll(300, TimeUnit.MILLISECONDS),
                    "one-speak: no duplicate merged event");
        } finally {
            JniLocalAsyncToolRuntime.setListener(null);
        }
    }

    @Test
    void merge_window_timeout_emits_placeholder() throws Exception {
        BlockingQueue<String> events = new LinkedBlockingQueue<>();
        JniLocalAsyncToolRuntime.setListener(events::add);
        try {
            String session = "jni-merge-timeout";
            String first = startWithGroup(session, "n1", "turn-t");
            String second = startWithGroup(session, "n2", "turn-t");
            JniLocalAsyncToolRuntime.nativeMarkRunning(first);
            JniLocalAsyncToolRuntime.nativeComplete(
                    "{\"taskId\":\"" + first + "\",\"result\":{\"output\":\"A\"}}");
            events.clear();

            Thread.sleep(5L);
            JniLocalAsyncToolRuntime.nativeSweep(System.currentTimeMillis() + 5_000L);

            JsonNode merged = nextEventOfType(events, "MERGED");
            assertNotNull(merged, "timed-out window must emit");
            assertTrue(merged.path("payload").path("timedOut").asBoolean());
            assertEquals("n2",
                    merged.path("payload").path("pendingCallIds").get(0).asText());
            assertNotNull(second);
        } finally {
            JniLocalAsyncToolRuntime.setListener(null);
        }
    }

    private static String startWithGroup(String session, String callId, String group)
            throws Exception {
        return MAPPER.readTree(JniLocalAsyncToolRuntime.nativeStart(
                "{\"sessionId\":\"" + session + "\",\"callId\":\"" + callId + "\","
                        + "\"toolName\":\"carControlAgent\",\"userQuery\":\"q\","
                        + "\"mergeGroupId\":\"" + group + "\"}"))
                .path("taskId").asText();
    }

    private static JsonNode nextEventOfType(BlockingQueue<String> events, String type)
            throws Exception {
        long deadline = System.currentTimeMillis() + 5_000L;
        while (System.currentTimeMillis() < deadline) {
            String json = events.poll(
                    Math.max(1, deadline - System.currentTimeMillis()),
                    TimeUnit.MILLISECONDS);
            if (json == null) {
                return null;
            }
            JsonNode node = MAPPER.readTree(json);
            if (type.equals(node.path("type").asText())) {
                return node;
            }
        }
        return null;
    }

    private static JsonNode nextEvent(BlockingQueue<String> events) throws Exception {
        String json = events.poll(5, TimeUnit.SECONDS);
        assertNotNull(json, "expected an event within 5s");
        return MAPPER.readTree(json);
    }
}
