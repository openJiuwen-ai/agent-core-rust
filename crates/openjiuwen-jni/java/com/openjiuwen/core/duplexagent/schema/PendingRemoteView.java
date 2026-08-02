/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * Read-only application view of a pending remote delegation (input_required / gated park sticky).
 * <p>
 * Prefer this over the framework persistence DTO in {@code duplexagent.delegation}.
 */
public record PendingRemoteView(
        String remoteAgentId,
        String childConversationId,
        String remoteBaseUrl,
        String a2aTaskId,
        String mcpTaskId,
        String pendingPrompt,
        boolean asyncMcpInFlight) {
}
