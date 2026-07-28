/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * Lifecycle of a toolCall parked for SA cross-DA gate (approve before MCP).
 */
public enum GatedToolCallStatus {
    /** Planned; MCP must not run; ReactLoop may await release up to a timeout. */
    WAITING,
    /** SA approved; MCP may run with the same callId; still protected from placeholder until real T. */
    APPROVED,
    /**
     * Await timed out: foreground ReactLoop continues without this toolCall.
     * Same callId remains resumable when SA later sends {@code __GATED_TOOL_APPROVE__}.
     */
    BACKGROUND
}
