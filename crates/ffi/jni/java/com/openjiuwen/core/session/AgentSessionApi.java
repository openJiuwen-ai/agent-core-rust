/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session;

import com.openjiuwen.core.session.checkpointer.CheckpointerFactory;
import com.openjiuwen.core.session.config.Config;
import com.openjiuwen.core.session.interaction.SimpleAgentInteraction;
import com.openjiuwen.core.session.internal.AgentSession;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.session.stream.StreamWriter;
import com.openjiuwen.core.session.stream.TraceSchema;

import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import java.util.LinkedHashMap;

/**
 * User-facing agent session providing high-level API for agent lifecycle management.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (constructors,
 * methods, the {@code runState} field, {@code getInner()}) mirrors the vendored
 * {@code openjiuwen_src} original exactly so consuming subclasses such as
 * {@code TaskScopedAgentSessionApi} compile and operate unchanged. The behavioral backing is
 * the Rust {@code AgentSessionApi} via {@code JniAgentSessionApi} (full behavior sink +
 * native registration lands in Phase 3d). Until wired, methods that would cross the JNI
 * boundary keep the original Java-side wiring against the {@link AgentSession} inner.
 *
 * <p>Mirrors Python's {@code openjiuwen.core.session.agent.Session}.
 */
public class AgentSessionApi implements Session {

    private static final int PRE_DONE = 0x1;
    private static final int POST_DONE = 0x2;

    private final String sessionId;
    private final AgentSession inner;
    private final Object card;

    private final AtomicInteger runState = new AtomicInteger(0);
    private SimpleAgentInteraction interaction;

    public AgentSessionApi(String sessionId, Map<String, Object> envs, Object card) {
        this(sessionId, envs, card, null);
    }

    public AgentSessionApi(String sessionId, Map<String, Object> envs, Object card, List<StreamMode> streamModes) {
        this.sessionId = sessionId != null ? sessionId : UUID.randomUUID().toString();

        Config config = new Config();
        if (envs != null) {
            config.setEnvs(envs);
        }

        this.inner = new AgentSession(sessionId, config, null, card, streamModes);
        this.card = card;
    }

    public AgentSessionApi(String sessionId, Map<String, Object> envs) {
        this(sessionId, envs, null);
    }

    public AgentSessionApi(String sessionId) {
        this(sessionId, null, null);
    }

    public AgentSessionApi() {
        this(null, null, null);
    }

    @Override
    public String getSessionId() {
        return sessionId;
    }

    public Object getEnv(String key) {
        if (!(inner.config() != null)) {
            throw new IllegalStateException("getEnv() returned no value");
        }
        return inner.config().getEnv(key);
    }

    public Object getEnv(String key, Object defaultValue) {
        Object val = getEnv(key);
        return val != null ? val : defaultValue;
    }

    public Map<String, Object> getEnvs() {
        return inner.config() != null ? inner.config().getEnvs() : new LinkedHashMap<>();
    }

    public String getAgentId() {
        return inner.agentId();
    }

    public String getAgentName() {
        return inner.agentName();
    }

    public String getAgentDescription() {
        return inner.agentDescription();
    }

    public void updateState(Map<String, Object> data) {
        inner.state().updateGlobal(data);
    }

    public Object getState(Object key) {
        return inner.state().getGlobal(key);
    }

    @Override
    public Object getState(String key) {
        return getState((Object) key);
    }

    public Map<String, Object> dumpState() {
        return inner.state().dump();
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public void writeStream(Object data) {
        // getOutputWriter() 静态类型已是 StreamWriter，直接赋值即可。
        // 不能用 instanceof 模式：此处的模式是无条件模式，Java 17 不支持，
        // 而 Android 档位（android/full 等）按 -source 17 编译。
        StreamWriter writer = inner.streamWriterManager().getOutputWriter();
        if (writer != null) {
            writer.write(data);
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public void writeCustomStream(Map<String, Object> data) {
        StreamWriter writer = inner.streamWriterManager().getCustomWriter();
        if (writer != null) {
            writer.write(data);
            return;
        }
        StreamWriter outputWriter = inner.streamWriterManager().getOutputWriter();
        if (outputWriter != null) {
            outputWriter.write(new OutputSchema("custom", 0, data));
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public void writeTraceStream(TraceSchema data) {
        StreamWriter writer = inner.streamWriterManager().getTraceWriter();
        if (writer != null) {
            writer.write(data);
        }
    }

    @Deprecated
    public Iterator<Object> streamIterator() {
        return inner.streamWriterManager().streamIterator();
    }

    public void streamOutput(Consumer<Object> consumer) {
        inner.streamWriterManager().streamOutput(consumer);
    }

    public void preRun(Object inputs) {
        if ((runState.getAndUpdate(s -> s | PRE_DONE) & PRE_DONE) != 0) {
            return;
        }
        CheckpointerFactory.getCheckpointer().preAgentExecute(inner, inputs);
    }

    public void postRun() {
        if ((runState.getAndUpdate(s -> s | POST_DONE) & POST_DONE) != 0) {
            return;
        }
        inner.streamWriterManager().getStreamEmitter().close();
        if (inner.checkpointerTyped() != null) {
            inner.checkpointerTyped().postAgentExecute(inner);
        }
    }

    public void resetRunState() {
        runState.set(0);
    }

    // ANDROID_PROFILE_BEGIN:workflow
    public WorkflowSessionApi createWorkflowSession() {
        return new WorkflowSessionApi(inner, getSessionId());
    }

    // ANDROID_PROFILE_END
    public void interact(Object value) {
        if (interaction == null) {
            interaction = new SimpleAgentInteraction(inner);
        }
        interaction.waitUserInputs(value != null ? value.toString() : null);
    }

    public AgentSession getInner() {
        return inner;
    }

    public static AgentSessionApi create(String sessionId, Map<String, Object> envs, Object card) {
        return new AgentSessionApi(sessionId, envs, card);
    }

    public static AgentSessionApi create(String sessionId, Map<String, Object> envs, Object card,
                                         List<StreamMode> streamModes) {
        return new AgentSessionApi(sessionId, envs, card, streamModes);
    }
}
