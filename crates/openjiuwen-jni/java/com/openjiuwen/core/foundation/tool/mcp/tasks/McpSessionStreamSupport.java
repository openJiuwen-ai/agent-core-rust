/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.CockpitAgentSessionApi;

/**
 * @deprecated Use {@link CockpitAgentSessionApi} static helpers instead.
 */
@Deprecated
public final class McpSessionStreamSupport {

    private McpSessionStreamSupport() {
    }

    public static boolean streamEmitterIsClosed(AgentSessionApi session) {
        return CockpitAgentSessionApi.streamEmitterIsClosed(session);
    }

    public static void reopenStreamIfNeeded(AgentSessionApi session) {
        CockpitAgentSessionApi.reopenStreamIfNeeded(session);
    }
}
