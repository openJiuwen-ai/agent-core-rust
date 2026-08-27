/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.jni.JniMcpAsyncTaskOps;

import java.util.Map;

/**
 * Layer B helpers for resolving and settling MCP async task progress payloads.
 * Logic lives in rust; this shell hydrates Java DTOs for Demo / Handoff.
 */
public final class McpAsyncTaskProgressSupport {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private McpAsyncTaskProgressSupport() {
    }

    /**
     * Resolves the progress payload for a background completion round.
     * Prefers the task-bound payload on {@link ReactLoop}; falls back to the
     * rust holder cache (destructive poll, then non-destructive peek).
     */
    public static McpAsyncTaskProgressPayload resolveProgressPayload(String mcpTaskId) {
        McpAsyncTaskProgressPayload payload = ReactLoop.getMcpAsyncTaskProgressPayload();
        if (payload != null) {
            return payload;
        }
        String json = JniMcpAsyncTaskOps.resolveProgressPayloadJson(mcpTaskId);
        if (json == null || json.isBlank()) {
            return null;
        }
        try {
            Map<String, Object> map = MAPPER.readValue(json, new TypeReference<>() {});
            return McpAsyncTaskProgressPayload.fromProgressMap(map);
        } catch (Exception e) {
            return null;
        }
    }

    /**
     * Cleans up holder state and releases delivery latches after A2A settle.
     */
    public static void afterProgressSettled(String mcpTaskId, String stage) {
        JniMcpAsyncTaskOps.afterProgressSettled(mcpTaskId, stage);
    }
}
