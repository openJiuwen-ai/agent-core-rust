/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.session.internal.AgentSession;
import com.openjiuwen.core.session.stream.AsyncStreamQueue;
import com.openjiuwen.core.session.stream.StreamEmitter;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.session.stream.StreamWriter;

import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BiConsumer;

/**
 * Extension-layer {@link AgentSessionApi} with task-scoped stream routing,
 * deferred checkpoint when sibling parallel streams remain active, and MCP async
 * stream reopen helpers ({@link #reopenStreamIfNeeded()}).
 *
 * <p>This type is {@code final}: apps must not subclass it. Register demo/product
 * fields via {@link Builder#attr(String, Object)} / {@link #putAttr(String, Object)}
 * and lifecycle via {@link Builder#onPreRun(BiConsumer)}.
 */
public final class TaskScopedAgentSessionApi extends AgentSessionApi {

    private static final int POST_DONE = 0x2;

    private final Map<String, StreamWriter<?>> taskWriters = new ConcurrentHashMap<>();
    private final ConcurrentHashMap<String, Object> attrs = new ConcurrentHashMap<>();
    private final List<BiConsumer<TaskScopedAgentSessionApi, Object>> preRunHooks = new ArrayList<>();
    private volatile String currentTaskId;

    private TaskScopedAgentSessionApi(String sessionId, Map<String, Object> envs, Object card) {
        super(sessionId, envs, card);
    }

    private TaskScopedAgentSessionApi(String sessionId, Map<String, Object> envs, Object card,
                                      List<StreamMode> streamModes) {
        super(sessionId, envs, card, streamModes);
    }

    public static Builder builder() {
        return new Builder();
    }

    public static TaskScopedAgentSessionApi create(String sessionId, Map<String, Object> envs, Object card) {
        return builder().sessionId(sessionId).envs(envs).card(card).build();
    }

    public static TaskScopedAgentSessionApi create(String sessionId, Map<String, Object> envs, Object card,
                                                   List<StreamMode> streamModes) {
        return builder().sessionId(sessionId).envs(envs).card(card).streamModes(streamModes).build();
    }

    public static AgentSessionApi ensure(AgentSessionApi session) {
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            return taskSession;
        }
        return session;
    }

    public Object getAttr(String key) {
        if (key == null) {
            throw new IllegalStateException("getAttr() returned no value");
        }
        return attrs.get(key);
    }

    @SuppressWarnings("unchecked")
    public <T> T getAttr(String key, Class<T> type) {
        Object value = getAttr(key);
        if (value == null || type == null || !type.isInstance(value)) {
            throw new IllegalStateException("getAttr() returned no value");
        }
        return (T) value;
    }

    public Object getAttr(String key, Object defaultValue) {
        Object value = getAttr(key);
        return value != null ? value : defaultValue;
    }

    public void putAttr(String key, Object value) {
        if (key == null || key.isBlank()) {
            return;
        }
        if (value == null) {
            attrs.remove(key);
            return;
        }
        attrs.put(key, value);
    }

    public Map<String, Object> getAttrs() {
        return Map.copyOf(attrs);
    }

    public boolean hasAttr(String key) {
        return key != null && attrs.containsKey(key);
    }

    /**
     * Register an additional preRun hook after construction (e.g. late wiring).
     */
    public void addPreRunHook(BiConsumer<TaskScopedAgentSessionApi, Object> hook) {
        if (hook != null) {
            preRunHooks.add(hook);
        }
    }

    @Override
    public void preRun(Object inputs) {
        super.preRun(inputs);
        for (BiConsumer<TaskScopedAgentSessionApi, Object> hook : List.copyOf(preRunHooks)) {
            hook.accept(this, inputs);
        }
    }

    public void bindTaskWriter(String taskId, StreamWriter<?> writer) {
        if (taskId == null || writer == null) {
            return;
        }
        taskWriters.put(taskId, writer);
    }

    public void unbindTaskWriter(String taskId) {
        if (taskId != null) {
            taskWriters.remove(taskId);
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public void bindStreamTaskWriter(String taskId) {
        // getOutputWriter() 静态类型已是 StreamWriter，直接赋值（Java 17 不支持无条件 instanceof 模式）。
        StreamWriter writer = getInner().streamWriterManager().getOutputWriter();
        bindTaskWriter(taskId, writer);
    }

    public void setCurrentTask(String taskId) {
        this.currentTaskId = taskId;
    }

    public void clearCurrentTask() {
        this.currentTaskId = null;
    }

    @Override
    @SuppressWarnings({"unchecked", "rawtypes"})
    public void writeStream(Object data) {
        writeStreamForTask(currentTaskId, data);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public void writeStreamForTask(String taskId, Object data) {
        // resolveOutputWriter 无可用写入器时抛异常，不会返回 null。
        StreamWriter writer = resolveOutputWriter(taskId);
        writer.write(data);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private StreamWriter resolveOutputWriter(String taskId) {
        if (taskId != null) {
            StreamWriter bound = taskWriters.get(taskId);
            if (bound != null) {
                return bound;
            }
        }
        StreamWriter resolved = getInner().streamWriterManager().getOutputWriter();
        if (resolved == null) {
            throw new IllegalStateException("resolveOutputWriter() returned no value");
        }
        return resolved;
    }

    public boolean streamEmitterIsClosed() {
        return streamEmitterIsClosed(this);
    }

    public void reopenStream() {
        reopenStream(this);
    }

    public void reopenStreamIfNeeded() {
        reopenStreamIfNeeded(this);
    }

    public static boolean streamEmitterIsClosed(AgentSessionApi session) {
        StreamEmitter emitter = resolveEmitter(session);
        return emitter == null || emitter.isClosed();
    }

    public static void reopenStreamIfNeeded(AgentSessionApi session) {
        if (session == null) {
            return;
        }
        StreamEmitter emitter = resolveEmitter(session);
        if (emitter == null) {
            return;
        }
        AsyncStreamQueue queue = emitter.getStreamQueue();
        boolean emitterClosed = emitter.isClosed();
        boolean queueClosed = queue != null && queue.isClosed();
        if (!emitterClosed && !queueClosed) {
            session.resetRunState();
            return;
        }
        if (queue != null) {
            drainBackingQueue(queue);
            if (queueClosed) {
                reopenQueue(queue);
            }
        }
        if (emitterClosed) {
            reopenEmitter(emitter);
        }
        session.resetRunState();
        Loggers.SESSION.info(
                "[TASK-SESSION] reopened sessionId={}, emitterClosed={}, queueClosed={}",
                session.getSessionId(), emitterClosed, queueClosed);
    }

    public static void reopenStream(AgentSessionApi session) {
        if (session == null) {
            return;
        }
        StreamEmitter emitter = resolveEmitter(session);
        if (emitter == null) {
            return;
        }
        AsyncStreamQueue queue = emitter.getStreamQueue();
        if (queue != null) {
            drainBackingQueue(queue);
            if (queue.isClosed()) {
                reopenQueue(queue);
            }
        }
        if (emitter.isClosed()) {
            reopenEmitter(emitter);
        }
        session.resetRunState();
        Loggers.SESSION.debug("[TASK-SESSION] reopenStream sessionId={}", session.getSessionId());
    }

    @Override
    public void postRun() {
        markPostDone();
        AgentSession inner = getInner();
        closeEmitterIfOpen(inner);
        runCheckpoint(inner);
    }

    public void flushCheckpointIfIdle() {
        if (!isPostDone()) {
            return;
        }
        AgentSession inner = getInner();
        closeEmitterIfOpen(inner);
        runCheckpoint(inner);
    }

    private static void closeEmitterIfOpen(AgentSession inner) {
        if (inner == null || inner.streamWriterManager() == null) {
            return;
        }
        StreamEmitter emitter = inner.streamWriterManager().getStreamEmitter();
        if (emitter != null && !emitter.isClosed()) {
            emitter.close();
        }
    }

    private void runCheckpoint(AgentSession inner) {
        if (inner != null && inner.checkpointerTyped() != null) {
            inner.checkpointerTyped().postAgentExecute(inner);
        }
    }

    private boolean markPostDone() {
        // runState 是父类的包级字段，与子类同包，可直接访问（不再反射）。
        if (runState == null) {
            return true;
        }
        return (runState.getAndUpdate(state -> state | POST_DONE) & POST_DONE) == 0;
    }

    private boolean isPostDone() {
        return runState != null && (runState.get() & POST_DONE) != 0;
    }

    private static StreamEmitter resolveEmitter(AgentSessionApi session) {
        if (session.getInner() == null || session.getInner().streamWriterManager() == null) {
            throw new IllegalStateException("resolveEmitter() returned no value");
        }
        return session.getInner().streamWriterManager().getStreamEmitter();
    }

    private static void reopenEmitter(StreamEmitter emitter) {
        // StreamEmitter 暴露了 reopen()，直接用公共 API，避免反射改私有字段。
        emitter.reopen();
    }

    private static void reopenQueue(AsyncStreamQueue queue) {
        queue.reopen();
    }

    private static void drainBackingQueue(AsyncStreamQueue queue) {
        int cleared = queue.drainBackingQueue();
        if (cleared > 0) {
            Loggers.SESSION.info("[TASK-SESSION] stream queue cleared, clearedItems={}", cleared);
        }
    }

    /**
     * Fluent construction for task-scoped sessions. Prefer this over subclassing.
     */
    public static final class Builder {
        private String sessionId;
        private Map<String, Object> envs;
        private Object card;
        private List<StreamMode> streamModes;
        private final Map<String, Object> attrs = new LinkedHashMap<>();
        private final List<BiConsumer<TaskScopedAgentSessionApi, Object>> preRunHooks = new ArrayList<>();

        public Builder sessionId(String sessionId) {
            this.sessionId = sessionId;
            return this;
        }

        public Builder envs(Map<String, Object> envs) {
            this.envs = envs;
            return this;
        }

        public Builder card(Object card) {
            this.card = card;
            return this;
        }

        public Builder streamModes(List<StreamMode> streamModes) {
            this.streamModes = streamModes;
            return this;
        }

        public Builder attr(String key, Object value) {
            if (key != null && !key.isBlank() && value != null) {
                attrs.put(key, value);
            }
            return this;
        }

        public Builder attrs(Map<String, Object> values) {
            if (values != null) {
                for (Map.Entry<String, Object> entry : values.entrySet()) {
                    attr(entry.getKey(), entry.getValue());
                }
            }
            return this;
        }

        public Builder onPreRun(BiConsumer<TaskScopedAgentSessionApi, Object> hook) {
            if (hook != null) {
                preRunHooks.add(hook);
            }
            return this;
        }

        public TaskScopedAgentSessionApi build() {
            TaskScopedAgentSessionApi session = streamModes != null
                    ? new TaskScopedAgentSessionApi(sessionId, envs, card, streamModes)
                    : new TaskScopedAgentSessionApi(sessionId, envs, card);
            for (Map.Entry<String, Object> entry : attrs.entrySet()) {
                session.attrs.put(entry.getKey(), entry.getValue());
            }
            session.preRunHooks.addAll(preRunHooks);
            return session;
        }
    }
}
