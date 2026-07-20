/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.CockpitControllerConfigSupport;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.session.Session;

import java.util.List;

/**
 * {@link ContextEngine} that wraps the shared session buffer ({@code default_context_id})
 * with {@link SessionLockedModelContext} when parallel same-session queries are enabled.
 */
public class CockpitContextEngine extends ContextEngine {

    private volatile ControllerConfig controllerConfig;

    public CockpitContextEngine(ContextEngineConfig config) {
        super(config);
    }

    public void setControllerConfig(ControllerConfig controllerConfig) {
        this.controllerConfig = controllerConfig;
    }

    @Override
    public ModelContext createContext(
            String contextId,
            Session session,
            List<ProcessorSpec> processors,
            List<BaseMessage> historyMessages,
            TokenCounter tokenCounter) {
        ModelContext context = super.createContext(
                contextId, session, processors, historyMessages, tokenCounter);
        return maybeWrapSharedBuffer(context);
    }

    @Override
    public ModelContext getContext(String contextId, String sessionId) {
        ModelContext context = super.getContext(contextId, sessionId);
        return maybeWrapSharedBuffer(context);
    }

    private ModelContext maybeWrapSharedBuffer(ModelContext context) {
        if (context == null || !shouldLockSharedBuffer(context)) {
            return context;
        }
        return SessionLockedModelContext.wrap(context);
    }

    private boolean shouldLockSharedBuffer(ModelContext context) {
        if (!CockpitControllerConfigSupport.isSessionSharedBufferLockEnabled(controllerConfig)) {
            return false;
        }
        return SessionSharedBufferLock.isSharedSessionBuffer(context.contextId());
    }
}
