/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

import com.fasterxml.jackson.annotation.JsonProperty;
import lombok.Data;
import lombok.EqualsAndHashCode;
import lombok.NoArgsConstructor;
import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;

/**
 * Extension MCP tool card carrying {@code execution.taskSupport} from MCP server listings.
 */
@Data
@NoArgsConstructor
@EqualsAndHashCode(callSuper = true)
public class McpTaskToolCard extends McpToolCard {

    /** MCP execution.taskSupport value: required, optional, forbidden. */
    @JsonProperty("task_support")
    private String taskSupport;
}

