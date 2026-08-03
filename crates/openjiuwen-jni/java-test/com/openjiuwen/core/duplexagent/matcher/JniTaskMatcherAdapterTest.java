/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.google.gson.Gson;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Pure-Java coverage for {@link JniTaskMatcherAdapter} JSON bridging
 * (no native library required).
 */
class JniTaskMatcherAdapterTest {

    private static final Gson GSON = new Gson();

    private final TaskMatcher stub = new TaskMatcher() {
        @Override
        public int getPriority() {
            return 3;
        }

        @Override
        public String getMatcherId() {
            return "stub_matcher";
        }

        @Override
        public MatchResult match(String query, MatchContext context) {
            if (query != null && query.contains("天气")) {
                return MatchResult.qaMatched(getMatcherId(), getPriority(), "晴天");
            }
            if (query != null && query.contains("空调")) {
                return MatchResult.matched(
                        getMatcherId(), getPriority(), "car_control",
                        Map.of("action", "open", "target", "ac"));
            }
            return MatchResult.noMatch(getMatcherId(), getPriority());
        }

        @Override
        public List<ToolCall> buildToolCalls(MatchResult result, MatchContext context, Task task) {
            if (!result.matched() || result.params() == null) {
                return List.of();
            }
            ToolCall call = new ToolCall();
            call.setId(getMatcherId());
            call.setName("car_control");
            call.setArguments(GSON.toJson(result.params()));
            return List.of(call);
        }
    };

    @Test
    void matchSerializesQaPreset() {
        JniTaskMatcherAdapter adapter = new JniTaskMatcherAdapter(stub);
        String json = adapter.match("今天天气", "{\"sessionId\":\"s1\"}");
        JsonObject obj = JsonParser.parseString(json).getAsJsonObject();
        assertTrue(obj.get("matched").getAsBoolean());
        assertEquals("qa_direct", obj.get("taskType").getAsString());
        assertEquals("晴天", obj.get("presetAnswer").getAsString());
    }

    @Test
    void matchSerializesNoMatch() {
        JniTaskMatcherAdapter adapter = new JniTaskMatcherAdapter(stub);
        String json = adapter.match("hello", "{}");
        JsonObject obj = JsonParser.parseString(json).getAsJsonObject();
        assertFalse(obj.get("matched").getAsBoolean());
        assertEquals("stub_matcher", obj.get("matcherId").getAsString());
    }

    @Test
    void buildToolCallsUsesHistoryFromContextJson() {
        JniTaskMatcherAdapter adapter = new JniTaskMatcherAdapter(stub);
        String resultJson = adapter.match("打开空调", "{\"sessionId\":\"s1\",\"historyQueries\":[\"prev\"]}");
        String callsJson = adapter.buildToolCalls(resultJson, "{\"historyQueries\":[\"prev\"]}", null);
        ToolCall[] calls = GSON.fromJson(callsJson, ToolCall[].class);
        assertEquals(1, calls.length);
        assertEquals("car_control", calls[0].getName());
        assertTrue(calls[0].getArguments().contains("\"action\":\"open\""));
    }
}
