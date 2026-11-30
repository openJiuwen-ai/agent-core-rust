/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.Collections;
import java.util.Iterator;
import java.util.List;

/**
 * Controller-based agent implementation: wraps a {@link Controller} with session lifecycle,
 * context engine, and invoke/stream entry points.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (3 constructors,
 * {@code getController}, {@code getContextEngine}, {@code invoke}, {@code stream},
 * {@code releaseSession}, {@code configure}, {@code getConfig}) mirrors the vendored
 * {@code openjiuwen_src} original so the app ({@code instanceof ControllerAgent} checks
 * and {@code controllerAgent.getController()} calls) compile and operate unchanged. The
 * behavioral backing is the Rust {@code ControllerAgent} (full behavior sink + native
 * registration lands in Phase 3d).
 *
 * <p>Until wired, {@code invoke}/{@code stream} raise {@link UnsupportedOperationException};
 * the ctor still composes the {@link Controller}/{@link ContextEngine} so getters return
 * non-null instances.
 *
 * <p>Mirrors Python's {@code openjiuwen.core.singleagent.controller_agent.ControllerAgent}.
 */
public class ControllerAgent extends BaseAgent {

    private ControllerConfig config;
    private final Controller controller;
    private ContextEngine contextEngine;

    public ControllerAgent(AgentCard card, Controller controller) {
        this(card, controller, null, null);
    }

    public ControllerAgent(AgentCard card, Controller controller, ControllerConfig config) {
        this(card, controller, config, null);
    }

    protected ControllerAgent(AgentCard card, Controller controller, ControllerConfig config,
                              ContextEngineConfig contextEngineConfig) {
        super(card);
        this.config = config != null ? config : new ControllerConfig();
        this.contextEngine = new ContextEngine(
                contextEngineConfig != null ? contextEngineConfig : ContextEngineConfig.builder().build());
        this.controller = controller;
        if (controller != null) {
            controller.init(null, this.config, getAbilityManager(), this.contextEngine);
        }
    }

    @Override
    public BaseAgent configure(Object config) {
        throw new UnsupportedOperationException("configure not exercised on production paths");
    }

    @Override
    public Object getConfig() {
        return config;
    }

    public Controller getController() {
        return controller;
    }

    public ContextEngine getContextEngine() {
        return contextEngine;
    }

    public void releaseSession(String sessionId) {
        throw new UnsupportedOperationException("releaseSession not wired until Phase 3d");
    }

    public ControllerOutput invoke(Object inputs, Session session) {
        if (controller == null) {
            throw new UnsupportedOperationException("invoke not wired until Phase 3d");
        }
        if (inputs instanceof InputEvent inputEvent && session instanceof AgentSessionApi agentSession) {
            return controller.invoke(inputEvent, agentSession);
        }
        throw new UnsupportedOperationException("invoke not wired until Phase 3d");
    }

    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> streamModes) {
        if (controller == null) {
            throw new UnsupportedOperationException("stream not wired until Phase 3d");
        }
        if (inputs instanceof InputEvent inputEvent && session instanceof AgentSessionApi agentSession) {
            return controller.stream(inputEvent, agentSession, streamModes);
        }
        return Collections.emptyIterator();
    }
}
