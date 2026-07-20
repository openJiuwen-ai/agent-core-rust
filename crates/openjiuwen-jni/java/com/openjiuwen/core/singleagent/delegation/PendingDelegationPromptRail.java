/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;

import java.util.List;

/**
 * Injects pending remote delegation context for the LLM before each model call.
 */
public class PendingDelegationPromptRail extends AgentRail {

    public PendingDelegationPromptRail() {
        setPriority(15);
    }

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        if (ctx.getExtra() == null) {
            return;
        }
        if (Boolean.TRUE.equals(ctx.getExtra().get(PendingRemoteDelegationKeys.PROMPT_INJECTED_EXTRA))) {
            return;
        }
        if (!(ctx.getSession() instanceof AgentSessionApi session)) {
            return;
        }
        PendingRemoteDelegation pending = PendingRemoteDelegationStore.get(session);
        if (pending == null) {
            return;
        }
        ModelContext modelContext = ctx.getContext();
        if (modelContext == null) {
            return;
        }
        modelContext.addMessages(List.of(new SystemMessage(PendingRemoteDelegationStore.formatForPrompt(pending))));
        ctx.getExtra().put(PendingRemoteDelegationKeys.PROMPT_INJECTED_EXTRA, true);
    }
}
