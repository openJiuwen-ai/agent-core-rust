/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp;

import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskMetadata;
import com.openjiuwen.core.duplexagent.mcp.tasks.McpTaskSupportMode;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;

/**
 * Factory helpers for upgrading upstream {@link McpToolCard} to {@link DuplexMcpToolCard}.
 */
public final class DuplexMcpToolCards {

    private static final ConcurrentHashMap<String, String> TASK_SUPPORT_BY_TOOL_ID = new ConcurrentHashMap<>();

    private DuplexMcpToolCards() {
    }

    public static void registerTaskSupport(String toolId, String taskSupport) {
        if (toolId != null && !toolId.isBlank() && taskSupport != null && !taskSupport.isBlank()) {
            TASK_SUPPORT_BY_TOOL_ID.put(toolId, taskSupport);
        }
    }

    public static DuplexMcpToolCard upgrade(McpToolCard base) {
        return upgrade(base, null);
    }

    public static DuplexMcpToolCard upgrade(McpToolCard base, Map<String, Object> rawToolMap) {
        if (base instanceof DuplexMcpToolCard duplexCard) {
            return duplexCard;
        }
        DuplexMcpToolCard card = new DuplexMcpToolCard();
        if (base.getId() != null) {
            card.setId(base.getId());
        }
        card.setName(base.getName());
        card.setDescription(base.getDescription());
        card.setInputParams(base.getInputParams());
        card.setProperties(base.getProperties());
        card.setServerName(base.getServerName());
        card.setServerId(base.getServerId());

        String taskSupport = null;
        if (rawToolMap != null && !rawToolMap.isEmpty()) {
            taskSupport = McpTaskMetadata.taskSupportFromToolMap(rawToolMap).name().toLowerCase();
        }
        if (taskSupport == null && base.getId() != null) {
            taskSupport = TASK_SUPPORT_BY_TOOL_ID.get(base.getId());
        }
        if (taskSupport == null && "media-agent-mcp".equals(base.getServerId())) {
            taskSupport = McpTaskSupportMode.REQUIRED.name().toLowerCase();
        }
        card.setTaskSupport(taskSupport);
        return card;
    }
}

