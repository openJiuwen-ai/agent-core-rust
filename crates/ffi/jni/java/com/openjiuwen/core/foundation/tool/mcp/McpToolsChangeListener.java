/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import java.util.List;

/**
 * Callback when an MCP server pushes {@code notifications/tools/list_changed}
 * and the client re-fetches the tool list.
 */
@FunctionalInterface
public interface McpToolsChangeListener {

    void onToolsChanged(List<McpToolCard> tools);
}
