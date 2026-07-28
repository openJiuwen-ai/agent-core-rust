/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.duplexagent.schema.McpAsyncTaskResultSink;

/**
 * Ability-manager surface that can expose the async MCP/result sink used by delegation/react.
 */
public interface McpAsyncResultSinkSource {

    McpAsyncTaskResultSink getMcpAsyncTaskResultSink();
}
