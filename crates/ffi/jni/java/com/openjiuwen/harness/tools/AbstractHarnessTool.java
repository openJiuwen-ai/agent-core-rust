/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.harness.tools;

import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.sysop.SysOperation;

import java.util.Iterator;
import java.util.Map;

/**
 * Base class for minimal harness tools.
 *
 * <p>Mirrors Python's base harness tool abstractions in
 * {@code openjiuwen.harness.tools.base_tool}.
 */
public abstract class AbstractHarnessTool extends Tool {

    protected final SysOperation sysOperation;

    protected AbstractHarnessTool(ToolCard card, SysOperation sysOperation) {
        super(card);
        this.sysOperation = sysOperation;
    }

    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        return java.util.List.of(invoke(inputs, kwargs)).iterator();
    }

    protected static ToolCard toolCard(String id, String name, String description) {
        // BaseCard 已提供公开 setter，无需反射写私有字段。
        ToolCard card = new ToolCard();
        card.setId(id);
        card.setName(name);
        card.setDescription(description);
        return card;
    }
}
