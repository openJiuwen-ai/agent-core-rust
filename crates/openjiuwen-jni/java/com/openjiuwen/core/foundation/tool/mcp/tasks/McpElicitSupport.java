/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import io.modelcontextprotocol.spec.McpSchema;

import java.util.Map;

/**
 * Helpers for MCP SDK 2.x elicitation types ({@link McpSchema.ElicitFormRequest},
 * {@link McpSchema.ElicitResult}).
 */
public final class McpElicitSupport {

    private McpElicitSupport() {
    }

    public static McpSchema.ElicitFormRequest formRequest(String message, Map<String, Object> requestedSchema) {
        return McpSchema.ElicitFormRequest.builder(message, requestedSchema).build();
    }

    public static Map<String, Object> requestedSchema(McpSchema.ElicitRequest request) {
        if (request instanceof McpSchema.ElicitFormRequest formRequest) {
            return formRequest.requestedSchema();
        }
        return Map.of();
    }

    public static McpSchema.ElicitResult decline() {
        return McpSchema.ElicitResult.builder(McpSchema.ElicitResult.Action.DECLINE).build();
    }

    public static McpSchema.ElicitResult accept(Map<String, Object> content) {
        return McpSchema.ElicitResult.builder(McpSchema.ElicitResult.Action.ACCEPT)
                .content(content)
                .build();
    }
}
