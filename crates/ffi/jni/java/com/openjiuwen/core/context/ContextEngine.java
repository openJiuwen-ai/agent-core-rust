/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.fasterxml.jackson.annotation.JsonAutoDetect;
import com.fasterxml.jackson.annotation.JsonProperty;
import com.openjiuwen.core.context.processor.ContextProcessor;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.context.token.TokenCounter;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniContextEngine;

import java.util.ArrayList;
import java.util.HashMap;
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
        String processedContextId = processContextId(contextId);
        String sessionId = session != null ? session.getSessionId() : "default_session_id";
        String cacheKey = sessionId + "_" + processedContextId;

        // Cache hit: reuse the existing context so messages committed to the
        // shared buffer persist across repeated createContext calls for the same
        // session+context (mirrors agent-core-java's contextPool). Persisted
        // session state is still re-hydrated on a hit.
        if (contextPool.containsKey(cacheKey)) {
            ModelContext cached = contextPool.get(cacheKey);
            loadStateFromSession(cached, session, historyMessages, processedContextId);
            return cached;
        }

        String contextHandle = JniContextEngine.createContext(new JniContextEngine.ContextCreateSpec(
                handle, contextId, sessionId, processors, historyMessages, tokenCounter));
        ModelContext context = lookupContext(contextHandle);
        // lookupContext 未命中时抛异常而不是返回 null，无需判空。
        contextPool.put(cacheKey, context);
        loadStateFromSession(context, session, historyMessages, processedContextId);
        return context;
    }

    public ModelContext createContext(String contextId, Session session) {
        return createContext(contextId, session, null, null, null);
    }

    public ModelContext getContext(String contextId, String sessionId) {
        // Mirrors agent-core-java: the pool is scoped to this engine instance, so
        // a fresh engine returns null and callers fall back to createContext.
        // Do NOT consult the global Rust CONTEXT_REGISTRY here - it is keyed only
        // by (sessionId, contextId) and would leak contexts across engine
        // instances (e.g. across test classes that reuse a sessionId), producing
        // stale shared-buffer pollution.
        String cacheKey = sessionId + "_" + processContextId(contextId);
        return contextPool.getOrDefault(cacheKey, null);
    }

    public ModelContext getContext(String contextId) {
        return getContext(contextId, "default_session_id");
    }

    public void saveContexts(Session session, List<String> contextIds) {
        String sessionId = session != null ? session.getSessionId() : "default_session_id";
        JniContextEngine.saveContexts(handle, sessionId, contextIds != null ? contextIds : new ArrayList<>());
    }

    /**
     * Registered processor classes (and optional factories) keyed by type name.
     *
     * <p>Mirrors the vendored {@code PROCESSOR_FACTORY_MAP}. In the Rust-sink
     * architecture the Rust controller attaches its own (Rust-registered)
     * processors to its own {@code ModelContext}; this Java map exists so that
     * class-load-time {@code registerProcessor} calls (e.g. from
     * {@code AgentConfigLoader}) no longer crash, and so the Java context path
     * can still resolve processor classes if exercised.
     */
    private static final Map<String, ProcessorRegistration> PROCESSOR_REGISTRY = new ConcurrentHashMap<>();

    private record ProcessorRegistration(
            Class<? extends ContextProcessor> clazz,
            java.util.function.Function<Object, ContextProcessor> factory) {
    }

    public static void registerProcessor(
            String processorType, Class<? extends ContextProcessor> processorClass) {
        registerProcessor(processorType, processorClass, null);
    }

    public static void registerProcessor(
            String processorType,
            Class<? extends ContextProcessor> processorClass,
            java.util.function.Function<Object, ContextProcessor> factory) {
        if (processorType == null || processorClass == null) {
            return;
        }
        PROCESSOR_REGISTRY.put(processorType, new ProcessorRegistration(processorClass, factory));
        attachNative(processorType);
    }

    /**
     * Build the Java processor Rust will call for {@code processorType}.
     * The optional factory receives the processor config as a map.
     */
    public static ContextProcessor instantiateProcessor(String processorType, String configJson) {
        ProcessorRegistration reg = PROCESSOR_REGISTRY.get(processorType);
        if (reg == null) {
            throw new IllegalStateException("未注册的 ContextProcessor: " + processorType);
        }
        if (reg.factory() != null) {
            ContextProcessor created = reg.factory().apply(JavaContextProcessorHost.configArgument(configJson));
            if (created == null) {
                throw new IllegalStateException("工厂返回了空的 ContextProcessor: " + processorType);
            }
            return created;
        }
        try {
            return reg.clazz().getDeclaredConstructor().newInstance();
        } catch (ReflectiveOperationException error) {
            throw new IllegalStateException("无法构造 ContextProcessor: " + processorType, error);
        }
    }

    public static void attachNativeProcessors() {
        for (String processorType : PROCESSOR_REGISTRY.keySet()) {
            attachNative(processorType);
        }
    }

    private static void attachNative(String processorType) {
        try {
            com.openjiuwen.jni.JniContextEngine.nativeRegisterJavaProcessor(processorType);
        } catch (UnsatisfiedLinkError error) {
            // The native library is not loaded yet. attachNativeProcessors runs again after it loads.
        }
    }

    public static Class<? extends ContextProcessor> getProcessorClass(String processorType) {
        ProcessorRegistration reg = processorType == null ? null : PROCESSOR_REGISTRY.get(processorType);
        if (!(reg != null)) {
            throw new IllegalStateException("getProcessorClass() returned no value");
        }
        return reg.clazz();
    }

    @JsonAutoDetect(fieldVisibility = JsonAutoDetect.Visibility.ANY)
    public static final class ProcessorSpec {
        private final String processorType;
        private final Object config;

        public ProcessorSpec(String processorType, Object config) {
            this.processorType = processorType;
            this.config = config;
        }

        @JsonProperty("processorType")
        public String getProcessorType() {
            return processorType;
        }

        @JsonProperty("config")
        public Object getConfig() {
            return config;
        }

        public String processorType() {
            return processorType;
        }

        public Object config() {
            return config;
        }
    }

    private ModelContext lookupContext(String contextHandle) {
        if (contextHandle == null || contextHandle.isEmpty() || "null".equals(contextHandle)) {
            throw new IllegalStateException("lookupContext() returned no value");
        }
        return new JniModelContext(contextHandle);
    }

    /**
     * Normalise a context id the way agent-core-java does: a null id collapses
     * to the shared-buffer sentinel {@code "default_context_id"} and dots
     * are replaced with underscores. This MUST stay in sync with the Rust
     * {@code context_key} sentinel in {@code jni_context_engine.rs}.
     */
    private static String processContextId(String contextId) {
        if (contextId == null) {
            return "default_context_id";
        }
        return contextId.replace(".", "_");
    }

    /**
     * Hydrate a context from persisted session state, mirroring agent-core-java's
     * {@code loadStateFromSession}. The session's {@code "context"} state holds a
     * map keyed by context id; each entry's {@code "messages"} list rebuilds the
     * buffer. When the session has no persisted context state this is a no-op,
     * so messages already committed to a shared buffer are preserved across
     * {@code createContext} calls. If {@code historyMessages} is non-empty it
     * overrides the persisted messages for this context id.
     *
     * <p>Inlined here (rather than going through {@code StatefulContext.loadState})
     * because {@link JniModelContext} is a thin Rust delegate and does not
     * implement {@code StatefulContext}; the wholesale {@code setMessages}
     * primitive is the correct restore path into Rust.
     */
    @SuppressWarnings("unchecked")
    private static void loadStateFromSession(
            ModelContext context,
            Session session,
            List<BaseMessage> historyMessages,
            String contextId) {
        if (context == null || session == null) {
            return;
        }
        Object rawStates = session.getState("context");
        if (!(rawStates instanceof Map)) {
            return;
        }
        Map<String, Object> states = (Map<String, Object>) rawStates;
        Map<String, Object> ctxState = (Map<String, Object>) states.getOrDefault(contextId, new HashMap<>());
        List<BaseMessage> messages = null;
        if (historyMessages != null && !historyMessages.isEmpty()) {
            messages = historyMessages;
        } else {
            Object rawMessages = ctxState.get("messages");
            if (rawMessages instanceof List) {
                messages = coerceMessages((List<Object>) rawMessages);
            }
        }
        if (messages != null && !messages.isEmpty()) {
            context.setMessages(messages, false);
        }
    }

    /**
     * Coerce a raw persisted message list (typed {@link BaseMessage} instances
     * when kept in-memory, as the tests do) into a typed list, skipping any
     * element that is not a {@link BaseMessage}.
     */
    private static List<BaseMessage> coerceMessages(List<Object> rawMessages) {
        List<BaseMessage> messages = new ArrayList<>(rawMessages.size());
        for (Object elem : rawMessages) {
            if (elem instanceof BaseMessage) {
                messages.add((BaseMessage) elem);
            }
        }
        return messages;
    }
}
