/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Helpers for reading task metadata from MCP tool listings.
 */
public final class McpTaskMetadata {

    private McpTaskMetadata() {
    }

    public static McpTaskSupportMode taskSupportFromToolMap(Map<String, Object> toolMap) {
        if (toolMap == null || toolMap.isEmpty()) {
            return McpTaskSupportMode.FORBIDDEN;
        }
        Object execution = toolMap.get("execution");
        if (execution instanceof Map<?, ?> executionMap) {
            Object taskSupport = executionMap.get("taskSupport");
            if (taskSupport == null) {
                taskSupport = executionMap.get("task_support");
            }
            if (taskSupport != null) {
                return McpTaskSupportMode.fromValue(String.valueOf(taskSupport));
            }
        }
        Object meta = toolMap.get("_meta");
        if (meta instanceof Map<?, ?> metaMap) {
            Object executionMeta = metaMap.get("execution");
            if (executionMeta instanceof Map<?, ?> executionMap) {
                Object taskSupport = executionMap.get("taskSupport");
                if (taskSupport != null) {
                    return McpTaskSupportMode.fromValue(String.valueOf(taskSupport));
                }
            }
        }
        return McpTaskSupportMode.FORBIDDEN;
    }

    public static Map<String, Object> buildTaskClientCapabilities() {
        Map<String, Object> toolCall = Map.of("call", Map.of());
        Map<String, Object> tools = Map.of("tools", toolCall);
        Map<String, Object> requests = Map.of("requests", tools);
        Map<String, Object> tasks = new LinkedHashMap<>();
        tasks.put("list", Map.of());
        tasks.put("cancel", Map.of());
        tasks.putAll(requests);
        return Map.of("tasks", tasks);
    }
}
