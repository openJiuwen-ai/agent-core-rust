/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.stream;

/**
 * Fine-grained agent stream event types aligned with the AgentScope {@code AgentEvent} model.
 */
public enum AgentStreamEventType {
    AGENT_START,
    AGENT_END,
    AGENT_RESULT,
    MODEL_CALL_START,
    MODEL_CALL_END,
    TEXT_BLOCK_START,
    TEXT_BLOCK_DELTA,
    TEXT_BLOCK_END,
    TOOL_CALL_START,
    TOOL_CALL_END,
    TOOL_RESULT_START,
    TOOL_RESULT_TEXT_DELTA,
    TOOL_RESULT_END
}
