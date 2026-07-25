/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskMetadata;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpTaskSupportMode;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Factory helpers for upgrading upstream {@link McpToolCard} to {@link CockpitMcpToolCard}.
 */
public final class CockpitMcpToolCards {

    private static final ConcurrentHashMap<String, String> TASK_SUPPORT_BY_TOOL_ID = new ConcurrentHashMap<>();

    private CockpitMcpToolCards() {
    }

    public static void registerTaskSupport(String toolId, String taskSupport) {
        if (toolId != null && !toolId.isBlank() && taskSupport != null && !taskSupport.isBlank()) {
            TASK_SUPPORT_BY_TOOL_ID.put(toolId, taskSupport);
        }
    }

    public static CockpitMcpToolCard upgrade(McpToolCard base) {
        return upgrade(base, null);
    }

    public static CockpitMcpToolCard upgrade(McpToolCard base, Map<String, Object> rawToolMap) {
        if (base instanceof CockpitMcpToolCard cockpitCard) {
            return cockpitCard;
        }
        CockpitMcpToolCard card = new CockpitMcpToolCard();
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
        if (taskSupport == null && "ui-agent-mcp".equals(base.getServerId())) {
            taskSupport = McpTaskSupportMode.REQUIRED.name().toLowerCase();
        }
        card.setTaskSupport(taskSupport);
        return card;
    }
}
