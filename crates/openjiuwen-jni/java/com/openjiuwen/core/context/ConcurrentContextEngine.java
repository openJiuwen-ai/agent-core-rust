/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.session.Session;

import java.util.List;

/**
 * {@link ContextEngine} that wraps the shared session buffer ({@code default_context_id})
 * with {@link SessionLockedModelContext} when shared-buffer locking is enabled by the caller.
 * <p>
 * Callers (e.g. controller / duplexagent) resolve config and pass the flag via
 * {@link #setSharedBufferLockEnabled(boolean)} — this class does not depend on controller config.
 */
public class ConcurrentContextEngine extends ContextEngine {

    private volatile boolean sharedBufferLockEnabled;

    public ConcurrentContextEngine(ContextEngineConfig config) {
        super(config);
    }

    /**
     * Enable wrapping the shared session buffer with {@link SessionLockedModelContext}.
     * Typically driven by parallel same-session query config, resolved outside context.
     */
    public void setSharedBufferLockEnabled(boolean sharedBufferLockEnabled) {
        this.sharedBufferLockEnabled = sharedBufferLockEnabled;
    }

    public boolean isSharedBufferLockEnabled() {
        return sharedBufferLockEnabled;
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
        if (!sharedBufferLockEnabled) {
            return false;
        }
        return SessionSharedBufferLock.isSharedSessionBuffer(context.contextId());
    }
}
