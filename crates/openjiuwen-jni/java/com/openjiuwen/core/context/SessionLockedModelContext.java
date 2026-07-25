/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.sysop.SysOperation;

import java.util.List;
import java.util.Map;

/**
 * {@link ModelContext} decorator that serializes all buffer reads and writes under
 * {@link SessionSharedBufferLock} for one session.
 */
public final class SessionLockedModelContext extends ModelContext {

    private final ModelContext delegate;

    public static ModelContext wrap(ModelContext delegate) {
        if (delegate == null || delegate instanceof SessionLockedModelContext) {
            return delegate;
        }
        return new SessionLockedModelContext(delegate);
    }

    private SessionLockedModelContext(ModelContext delegate) {
        this.delegate = delegate;
    }

    public ModelContext unwrap() {
        return delegate;
    }

    /** Unwrap nested locks to the underlying buffer context. */
    public static ModelContext unwrapFully(ModelContext context) {
        ModelContext current = context;
        while (current instanceof SessionLockedModelContext locked) {
            current = locked.unwrap();
        }
        return current;
    }

    @Override
    public int size() {
        return SessionSharedBufferLock.withExclusive(delegate.sessionId(), delegate::size);
    }

    @Override
    public List<BaseMessage> getMessages(Integer size, boolean withHistory) {
        return SessionSharedBufferLock.withExclusive(
                delegate.sessionId(), () -> delegate.getMessages(size, withHistory));
    }

    @Override
    public void setMessages(List<BaseMessage> messages, boolean withHistory) {
        SessionSharedBufferLock.runExclusive(
                delegate.sessionId(), () -> delegate.setMessages(messages, withHistory));
    }

    @Override
    public List<BaseMessage> popMessages(int size, boolean withHistory) {
        return SessionSharedBufferLock.withExclusive(
                delegate.sessionId(), () -> delegate.popMessages(size, withHistory));
    }

    @Override
    public void clearMessages(boolean withHistory) {
        SessionSharedBufferLock.runExclusive(
                delegate.sessionId(), () -> delegate.clearMessages(withHistory));
    }

    @Override
    public List<BaseMessage> addMessages(List<BaseMessage> messages) {
        return SessionSharedBufferLock.withExclusive(
                delegate.sessionId(), () -> delegate.addMessages(messages));
    }

    @Override
    public String compressContext(List<String> processorTypes, Map<String, Object> kwargs) {
        return SessionSharedBufferLock.withExclusive(
                delegate.sessionId(), () -> delegate.compressContext(processorTypes, kwargs));
    }

    @Override
    public ContextWindow getContextWindow(
            List<BaseMessage> systemMessages,
            List<ToolInfo> tools,
            Integer windowSize,
            Integer dialogueRound,
            Map<String, Object> kwargs) {
        return SessionSharedBufferLock.withExclusive(
                delegate.sessionId(),
                () -> delegate.getContextWindow(systemMessages, tools, windowSize, dialogueRound, kwargs));
    }

    @Override
    public ContextStats statistic() {
        return SessionSharedBufferLock.withExclusive(delegate.sessionId(), delegate::statistic);
    }

    @Override
    public String sessionId() {
        return delegate.sessionId();
    }

    @Override
    public String contextId() {
        return delegate.contextId();
    }

    @Override
    public String workspaceDir() {
        return delegate.workspaceDir();
    }

    @Override
    public SysOperation sysOperation() {
        return delegate.sysOperation();
    }

    @Override
    public TokenCounter tokenCounter() {
        return delegate.tokenCounter();
    }

    @Override
    public Tool reloaderTool() {
        return delegate.reloaderTool();
    }
}
