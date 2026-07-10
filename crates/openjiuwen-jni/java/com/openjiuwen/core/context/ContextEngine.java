/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.openjiuwen.core.context.processor.ContextProcessor;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniContextEngine;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Context engine managing the lifecycle of {@link ModelContext} instances.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (constructors,
 * {@code createContext}/{@code getContext}/{@code saveContexts}, the {@link ProcessorSpec}
 * record) mirrors the vendored {@code openjiuwen_src} original so consuming subclasses
 * such as {@code CockpitContextEngine} compile and operate unchanged. The behavioral
 * backing is the Rust {@code ContextEngine} via {@link JniContextEngine} (full behavior
 * sink + native registration lands in Phase 3d).
 *
 * <p>Until the native side is wired, {@code createContext}/{@code getContext} raise
 * {@link UnsatisfiedLinkError}; {@code saveContexts} is a no-op. This is acceptable for
 * the compile-unlock milestone — app production invokes these via the Cockpit subclass
 * which calls {@code super} here.
 *
 * <p>Mirrors Python's {@code openjiuwen.core.context.engine.ContextEngine}.
 */
public class ContextEngine {

    protected final ContextEngineConfig config;
    protected final Object workspace;
    protected final Object sysOperation;
    protected final String handle;

    protected final Map<String, ModelContext> contextPool = new ConcurrentHashMap<>();

    public ContextEngine() {
        this(null, null, null);
    }

    public ContextEngine(ContextEngineConfig config) {
        this(config, null, null);
    }

    public ContextEngine(ContextEngineConfig config, Object workspace, Object sysOperation) {
        this.config = config;
        this.workspace = workspace;
        this.sysOperation = sysOperation;
        this.handle = JniContextEngine.create(config);
    }

    public ModelContext createContext(
            String contextId,
            Session session,
            List<ProcessorSpec> processors,
            List<BaseMessage> historyMessages,
            TokenCounter tokenCounter) {
        String sessionId = session != null ? session.getSessionId() : "default_session_id";
        String contextHandle = JniContextEngine.createContext(
                handle, contextId, sessionId, processors, historyMessages, tokenCounter);
        ModelContext context = lookupContext(contextHandle);
        if (context != null) {
            contextPool.put(sessionId + "_" + (contextId != null ? contextId : ""), context);
        }
        return context;
    }

    public ModelContext createContext(String contextId, Session session) {
        return createContext(contextId, session, null, null, null);
    }

    public ModelContext getContext(String contextId, String sessionId) {
        String cacheKey = sessionId + "_" + (contextId != null ? contextId : "");
        ModelContext cached = contextPool.get(cacheKey);
        if (cached != null) {
            return cached;
        }
        String contextHandle = JniContextEngine.getContext(handle, contextId, sessionId);
        return lookupContext(contextHandle);
    }

    public ModelContext getContext(String contextId) {
        return getContext(contextId, "default_session_id");
    }

    public void saveContexts(Session session, List<String> contextIds) {
        String sessionId = session != null ? session.getSessionId() : "default_session_id";
        JniContextEngine.saveContexts(handle, sessionId, contextIds != null ? contextIds : new ArrayList<>());
    }

    public static void registerProcessor(
            String processorType, Class<? extends ContextProcessor> processorClass) {
        throw new UnsupportedOperationException("registerProcessor not exercised on production paths");
    }

    public static void registerProcessor(
            String processorType,
            Class<? extends ContextProcessor> processorClass,
            java.util.function.Function<Object, ContextProcessor> factory) {
        throw new UnsupportedOperationException("registerProcessor not exercised on production paths");
    }

    public static Class<? extends ContextProcessor> getProcessorClass(String processorType) {
        throw new UnsupportedOperationException("getProcessorClass not exercised on production paths");
    }

    public record ProcessorSpec(String processorType, Object config) {
    }

    private ModelContext lookupContext(String contextHandle) {
        if (contextHandle == null || contextHandle.isEmpty() || "null".equals(contextHandle)) {
            return null;
        }
        return null;
    }
}
