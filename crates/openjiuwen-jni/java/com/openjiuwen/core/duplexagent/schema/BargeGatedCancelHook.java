/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.session.AgentSessionApi;

/**
 * Optional host hook: on a new user turn, cancel stale gated sticky parks and close SA/DA
 * history with cancel mock T*A*.
 * <p>
 * Demo registers an implementation that owns {@code PendingGatedToolResumeStore} /
 * sticky scheduler. Core invokes this before in-flight placeholders.
 *
 * @deprecated use {@link GatedToolBargeCancelSupport.Handler}
 */
@Deprecated
@FunctionalInterface
public interface BargeGatedCancelHook {

    /**
     * @return true when a stale gated park was cancelled / closed
     */
    boolean onNewUserTurn(
            ContextEngine contextEngine,
            AgentSessionApi hostSession,
            String newUserQuery,
            GatedToolCancelTaFormatter cancelTaFormatter);
}
