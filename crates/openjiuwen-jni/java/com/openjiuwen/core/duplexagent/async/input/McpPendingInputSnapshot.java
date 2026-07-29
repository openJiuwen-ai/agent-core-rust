/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.input;

/**
 * Internal read-only view of an open MCP pending input request, built by
 * {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail} for delegate-session resume hints.
 * <p>
 * Applications customize hint wording via
 * {@link com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskPromptConfig#setDelegateResumeHintTemplate}
 * (placeholders {@code {mcp_task_id}}, {@code {correlation_id}}, {@code {example_content_json}});
 * they do not construct or import this type.
 */
public record McpPendingInputSnapshot(
        String mcpTaskId,
        String correlationId,
        String exampleContentJson) {
}
