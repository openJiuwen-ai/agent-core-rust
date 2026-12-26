/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session.internal;

import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.session.BaseSession;
import com.openjiuwen.core.session.callback.CallbackManager;
import com.openjiuwen.core.session.checkpointer.Checkpointer;
import com.openjiuwen.core.session.checkpointer.CheckpointerFactory;
import com.openjiuwen.core.session.config.Config;
import com.openjiuwen.core.session.state.AgentStateCollection;
import com.openjiuwen.core.session.state.State;
import com.openjiuwen.core.session.stream.StreamEmitter;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.session.stream.StreamWriterManager;

import java.util.List;

/**
 * Agent session providing full session lifecycle for an agent execution.
 *
 * <p>保存当前执行的会话标识、配置及运行状态。
 *
 * <p>Mirrors Python's {@code openjiuwen.core.session.internal.agent.AgentSession}.
 */
public class AgentSession extends BaseSession {

    private final String sessionId;
    private final Config configField;
    private final AgentStateCollection stateField;
    private final StreamWriterManager streamWriterManagerField;
    private final Checkpointer checkpointerField;
    private final Object card;

    public AgentSession(String sessionId, Config config, Checkpointer checkpointer, Object card) {
        this(sessionId, config, checkpointer, card, null);
    }

    public AgentSession(String sessionId, Config config, Checkpointer checkpointer, Object card,
                        List<StreamMode> streamModes) {
        this.sessionId = sessionId;
        this.configField = config != null ? config : new Config();
        this.stateField = new AgentStateCollection();
        this.streamWriterManagerField = new StreamWriterManager(new StreamEmitter(), streamModes);
        this.checkpointerField = checkpointer != null
                ? checkpointer
                : CheckpointerFactory.getCheckpointer();
        this.card = card;
    }

    public AgentSession(String sessionId, Config config, Checkpointer checkpointer) {
        this(sessionId, config, checkpointer, null);
    }

    public AgentSession(String sessionId, Config config) {
        this(sessionId, config, null, null);
    }

    public AgentSession(String sessionId) {
        this(sessionId, new Config(), null, null);
    }

    @Override
    public Config config() {
        return configField;
    }

    @Override
    public State state() {
        return stateField;
    }

    @Override
    public Object tracer() {
        throw new IllegalStateException("tracer() returned no value");
    }

    @Override
    public StreamWriterManager streamWriterManager() {
        return streamWriterManagerField;
    }

    @Override
    public CallbackManager callbackManager() {
        throw new UnsupportedOperationException("callbackManager() not exercised on production paths");
    }

    @Override
    public String sessionId() {
        return sessionId;
    }

    @Override
    public Object checkpointer() {
        return checkpointerField;
    }

    public Checkpointer checkpointerTyped() {
        return checkpointerField;
    }

    public String agentId() {
        if (configField != null) {
            Object agentConfig = configField.getAgentConfig();
            if (agentConfig instanceof Config.MetadataLike meta && meta.getId() != null) {
                return meta.getId();
            }
        }
        if (card instanceof BaseCard baseCard) {
            return baseCard.getId();
        }
        throw new IllegalStateException("agentId() returned no value");
    }

    public String agentName() {
        if (card instanceof BaseCard baseCard) {
            return baseCard.getName();
        }
        throw new IllegalStateException("agentName() returned no value");
    }

    public String agentDescription() {
        if (card instanceof BaseCard baseCard) {
            return baseCard.getDescription();
        }
        throw new IllegalStateException("agentDescription() returned no value");
    }
}
