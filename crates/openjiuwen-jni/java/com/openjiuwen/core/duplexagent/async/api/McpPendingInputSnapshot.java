/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

/**
 * Layer B view of an open MCP pending input request for delegate-session resume hints.
 */
public record McpPendingInputSnapshot(
        String mcpTaskId,
        String correlationId,
        String exampleContentJson) {
}
