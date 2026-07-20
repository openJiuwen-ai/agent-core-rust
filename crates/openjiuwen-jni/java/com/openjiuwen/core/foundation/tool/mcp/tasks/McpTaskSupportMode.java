/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import java.util.Locale;

/**
 * Tool-level task support declared by MCP servers via {@code execution.taskSupport}.
 */
public enum McpTaskSupportMode {
    REQUIRED,
    OPTIONAL,
    FORBIDDEN;

    public static McpTaskSupportMode fromValue(String raw) {
        if (raw == null || raw.isBlank()) {
            return FORBIDDEN;
        }
        return switch (raw.trim().toLowerCase(Locale.ROOT)) {
            case "required" -> REQUIRED;
            case "optional" -> OPTIONAL;
            default -> FORBIDDEN;
        };
    }
}
