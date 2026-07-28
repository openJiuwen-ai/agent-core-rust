/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

/**
 * Phase hint for {@link ReactLoop#addMessagesToContext} extensions.
 */
public enum ContextWritePhase {
    /** Initial system / user messages during {@link ReactLoop#prepareModelContext}. */
    INITIAL,
    /** Assistant message after each model call in the ReAct loop. */
    ASSISTANT,
    /** Tool result messages after tool execution. */
    TOOL_RESULTS
}
