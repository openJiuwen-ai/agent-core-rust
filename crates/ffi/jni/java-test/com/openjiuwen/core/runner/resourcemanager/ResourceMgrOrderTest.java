/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.resourcemanager;

import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

class ResourceMgrOrderTest {

    @Test
    void listToolsPreservesRegistrationOrder() {
        ResourceMgr resources = new ResourceMgr();
        resources.addTool(tool("alpha"), "test");
        resources.addTool(tool("middle"), "test");
        resources.addTool(tool("zulu"), "test");

        List<String> names = resources.listTools().stream()
                .map(tool -> tool.getCard().getName())
                .toList();

        assertEquals(List.of("alpha", "middle", "zulu"), names);
    }

    private static Tool tool(String name) {
        ToolCard card = ToolCard.builder()
                .id(name)
                .name(name)
                .description(name)
                .build();
        return new LocalFunction(card, inputs -> inputs);
    }
}
