/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;

import java.util.HashMap;
import java.util.Map;

/**
 * Matcher helpers: build framework {@link ToolCall}s from match params maps.
 */
public final class MatcherToolCallUtils {

    private static final ObjectMapper OBJECT_MAPPER = new ObjectMapper();

    private MatcherToolCallUtils() {
    }

    public static ToolCall fromMap(String id, String toolName, Map<String, Object> args) {
        try {
            String argumentsJson = OBJECT_MAPPER.writeValueAsString(args != null ? args : Map.of());
            return ToolCall.builder()
                    .id(id)
                    .name(toolName)
                    .arguments(argumentsJson)
                    .build();
        } catch (JsonProcessingException e) {
            throw new IllegalArgumentException("Failed to serialize tool call arguments", e);
        }
    }

    public static ToolCall single(String matcherId, String toolName, String action, String target) {
        Map<String, Object> args = new HashMap<>();
        args.put("action", action);
        args.put("target", target);
        return fromMap(matcherId, toolName, args);
    }
}
