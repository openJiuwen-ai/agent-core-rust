/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.extensions.a2a.server.transport.A2aResponseAssembler;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AResponse;
import org.a2aproject.sdk.jsonrpc.common.wrappers.SendStreamingMessageResponse;
import org.a2aproject.sdk.spec.A2AError;
import org.a2aproject.sdk.spec.TaskState;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 2c-β-7 A2A transport sink regression — CI-safe (no model endpoint, no Spring,
 * runs in the default {@code mvn test}). Verifies the sealed-hierarchy entry
 * point {@link A2aResponseAssembler}: a Rust {@code JsonRpcResponse} JSON value
 * (the wire shape {@code openjiuwen_core::extension::a2a::json_rpc_dispatch} produces) is
 * re-armed as an SDK {@link A2AResponse} such that {@link JsonUtil#toJson}
 * reproduces the same A2A-spec wire shape (jsonrpc/id/result|error) the Rust
 * dispatch emitted — so the demo SSE controller's {@code JsonUtil.toJson}
 * per-event path stays wire-faithful after the transport sink.
 */
@DisplayName("A2aResponseAssembler: Rust JsonRpcResponse → SDK A2AResponse wire fidelity")
class A2aResponseAssemblerTest {

    @Test
    @DisplayName("streaming task event: {jsonrpc,id,result:{task:{...}}} re-arms and re-serializes faithfully")
    void streamingTaskEventReArmsFaithfully() throws Exception {
        // Rust StreamResponse::Task → JsonRpcResponse::success(id, {"task":{...}}).
        // Task fields match the SDK Task record (camelCase; proto enum state).
        String rustEvent = "{\"jsonrpc\":\"2.0\",\"id\":\"s1\","
                + "\"result\":{\"task\":{"
                + "\"id\":\"t1\",\"contextId\":\"c1\","
                + "\"status\":{\"state\":\"TASK_STATE_COMPLETED\"},"
                + "\"artifacts\":[],\"history\":[]}}}";

        A2AResponse<?> response = A2aResponseAssembler.toResponse(rustEvent);
        assertTrue(response instanceof SendStreamingMessageResponse,
                "streaming task event should re-arm as SendStreamingMessageResponse, got " + response.getClass());
        assertEquals("s1", response.getId().toString());
        assertNotNull(response.getResult(), "result should carry the rebuilt Task event");

        // Round-trip via the same Gson the demo SSE controller uses (JsonUtil.toJson),
        // and assert the outer wire shape is reproduced.
        String wire = JsonUtil.toJson(response);
        com.google.gson.JsonObject parsed = com.google.gson.JsonParser.parseString(wire).getAsJsonObject();
        assertEquals("2.0", parsed.get("jsonrpc").getAsString());
        assertEquals("s1", parsed.get("id").getAsString());
        assertTrue(parsed.has("result"), "result present: " + wire);
        assertTrue(parsed.getAsJsonObject("result").has("task"),
                "result.task present (kind key matches Rust): " + wire);
        assertEquals(
                "TASK_STATE_COMPLETED",
                parsed.getAsJsonObject("result").getAsJsonObject("task")
                        .getAsJsonObject("status").get("state").getAsString(),
                "proto enum state survives the Gson round-trip: " + wire);
    }

    @Test
    @DisplayName("streaming artifactUpdate event re-arms with kind key 'artifactUpdate'")
    void streamingArtifactUpdateEventReArms() throws Exception {
        String rustEvent = "{\"jsonrpc\":\"2.0\",\"id\":7,"
                + "\"result\":{\"artifactUpdate\":{"
                + "\"taskId\":\"t2\",\"contextId\":\"c2\","
                + "\"artifact\":{\"artifactId\":\"agent-response\","
                + "\"parts\":[{\"text\":\"hello\"}]}}}}";
        A2AResponse<?> response = A2aResponseAssembler.toResponse(rustEvent);
        String wire = JsonUtil.toJson(response);
        com.google.gson.JsonObject parsed = com.google.gson.JsonParser.parseString(wire).getAsJsonObject();
        assertEquals(7, parsed.get("id").getAsInt());
        assertTrue(parsed.getAsJsonObject("result").has("artifactUpdate"),
                "kind key preserved: " + wire);
    }

    @Test
    @DisplayName("error response re-arms as A2AErrorResponse with code+message")
    void errorResponseReArms() throws Exception {
        // Rust JsonRpcResponse::error(id, JsonRpcError{code,message,data?}).
        String rustError = "{\"jsonrpc\":\"2.0\",\"id\":42,"
                + "\"error\":{\"code\":-32601,\"message\":\"method not found\"}}";
        A2AResponse<?> response = A2aResponseAssembler.toResponse(rustError);
        assertNotNull(response.getError(), "error populated");
        A2AError err = response.getError();
        assertEquals(Integer.valueOf(-32601), err.getCode());
        assertEquals("method not found", err.getMessage());

        String wire = JsonUtil.toJson(response);
        com.google.gson.JsonObject parsed = com.google.gson.JsonParser.parseString(wire).getAsJsonObject();
        assertEquals("2.0", parsed.get("jsonrpc").getAsString());
        assertEquals(42, parsed.get("id").getAsInt());
        assertTrue(parsed.has("error"), "error present: " + wire);
        assertEquals(-32601, parsed.getAsJsonObject("error").get("code").getAsInt());
        assertEquals("method not found", parsed.getAsJsonObject("error").get("message").getAsString());
    }

    @Test
    @DisplayName("numeric id and string id both survive")
    void idVariantsSurvive() throws Exception {
        // Full Task (id+contextId+status) so the SDK Task record rebuilds cleanly;
        // the point of this test is the json-rpc id round-trips regardless of type.
        String taskBase = "\"id\":\"t\",\"contextId\":\"c1\","
                + "\"status\":{\"state\":\"TASK_STATE_WORKING\"},"
                + "\"artifacts\":[],\"history\":[]";
        A2AResponse<?> num = A2aResponseAssembler.toResponse(
                "{\"jsonrpc\":\"2.0\",\"id\":99,\"result\":{\"task\":{" + taskBase + "}}}");
        assertEquals("99", num.getId().toString());
        A2AResponse<?> str = A2aResponseAssembler.toResponse(
                "{\"jsonrpc\":\"2.0\",\"id\":\"req-abc\",\"result\":{\"task\":{" + taskBase + "}}}");
        assertEquals("req-abc", str.getId().toString());
    }

    @Test
    @DisplayName("TaskState proto-enum names are the SDK enum names (no translation needed)")
    void taskStateNamesMatchSdk() {
        // The Rust protojson emits proto-format enum names (TASK_STATE_*);
        // the SDK TaskState enum uses the same names — confirm so the Gson
        // round-trip doesn't drop the state.
        boolean hasInputRequired = false;
        for (TaskState s : TaskState.values()) {
            if ("TASK_STATE_INPUT_REQUIRED".equals(s.name())) {
                hasInputRequired = true;
                break;
            }
        }
        assertTrue(hasInputRequired, "SDK TaskState.TASK_STATE_INPUT_REQUIRED must exist");
    }
}
