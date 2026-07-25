/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.CockpitContextEngine;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.controller.CockpitController;
import com.openjiuwen.core.controller.CockpitControllerConfig;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.RoutingEventHandler;
import com.openjiuwen.core.controller.modules.executor.ReActTaskExecutor;
import com.openjiuwen.core.controller.react.ReactLoop;
import com.openjiuwen.core.controller.react.ReactRuntimeConfig;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.ControllerOutputConverter;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.CockpitAgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.singleagent.delegation.InFlightDelegationKeys;

import java.beans.Introspector;
import java.beans.PropertyDescriptor;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

/**
 * ReAct controller agent with Matcher routing and {@link ReactLoop} task execution.
 */
public class ReActControllerAgent extends BaseAgent {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final CockpitAbilityManager cockpitAbilityManager = new CockpitAbilityManager();
    private ControllerConfig config;
    private final CockpitController controller;
    private final CockpitContextEngine contextEngine;
    private final ReactRuntimeConfig runtimeConfig;
    private final ReactLoop reactLoop;

    public ReActControllerAgent(AgentCard card, ReactRuntimeConfig runtimeConfig) {
        this(card, runtimeConfig, null);
    }

    public ReActControllerAgent(
            AgentCard card,
            ReactRuntimeConfig runtimeConfig,
            ContextEngineConfig contextEngineConfig) {
        super(card);
        this.config = new CockpitControllerConfig();
        ContextEngineConfig engineConfig = contextEngineConfig != null
                ? contextEngineConfig
                : ContextEngineConfig.builder().build();
        this.contextEngine = new CockpitContextEngine(engineConfig);
        this.contextEngine.setControllerConfig(this.config);
        this.controller = new CockpitController();
        this.runtimeConfig = runtimeConfig;
        this.reactLoop = createReactLoop(runtimeConfig);

        controller.init(getCard(), config, getAbilityManager(), contextEngine);
        controller.addTaskExecutor(
                ReActTaskExecutor.TASK_TYPE,
                deps -> new ReActTaskExecutor(deps, reactLoop, this));
        configureMatchers(controller);
        RoutingEventHandler routingEventHandler = new RoutingEventHandler(reactLoop, this);
        routingEventHandler.setMatcherRegistry(controller.getMatcherRegistry());
        controller.setEventHandler(routingEventHandler);
        controller.wireUaAtomicity(reactLoop);
    }

    protected ReactLoop createReactLoop(ReactRuntimeConfig runtimeConfig) {
        return new ReactLoop(runtimeConfig);
    }

    protected void configureMatchers(CockpitController controller) {
    }

    @Override
    public AbilityManager getAbilityManager() {
        return cockpitAbilityManager;
    }

    public ReactRuntimeConfig getRuntimeConfig() {
        return runtimeConfig;
    }

    public ReactLoop getReactLoop() {
        return reactLoop;
    }

    @Override
    public BaseAgent configure(Object config) {
        if (config instanceof ControllerConfig cc) {
            this.config = cc;
        } else if (config instanceof Map<?, ?> configMap) {
            this.config = mergeControllerConfig(configMap);
        }
        controller.setConfig(this.config);
        contextEngine.setControllerConfig(this.config);
        controller.wireUaAtomicity(reactLoop);
        return this;
    }

    @Override
    public Object getConfig() {
        return config;
    }

    public CockpitController getController() {
        return controller;
    }

    public ContextEngine getContextEngine() {
        return contextEngine;
    }

    public void releaseSession(String sessionId) {
        if (controller != null && controller.getEventQueue() != null) {
            controller.getEventQueue().unsubscribe(getCard().getId(), sessionId);
        }
        Runner.release(sessionId);
    }

    @Override
    public Object invoke(Object inputs, Session session) {
        if (controller == null) {
            throw new RuntimeException(
                    this.getClass().getSimpleName() + " has no controller, "
                            + "subclass should create controller before invocation"
            );
        }

        if (session == null) {
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", "session is required"
            );
        }

        try {
            return ControllerOutputConverter.toInvokeResult(invokeController(inputs, session));
        } catch (BaseError e) {
            throw e;
        } catch (RuntimeException e) {
            Loggers.AGENT.error("ReActControllerAgent invoke error: " + e.getMessage());
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", e.getMessage()
            );
        }
    }

    protected ControllerOutput invokeController(Object inputs, Session session) {
        InputEvent inputEvent = InputEvent.fromUserInput(inputs);
        AgentSessionApi agentSession = toAgentSession(session);
        return controller.invoke(inputEvent, agentSession);
    }

    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> streamModes) {
        if (controller == null) {
            throw new RuntimeException(
                    this.getClass().getSimpleName() + " has no controller"
            );
        }

        if (session == null) {
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", "session is required"
            );
        }

        InputEvent inputEvent = InputEvent.fromUserInput(inputs);
        if (inputs instanceof Map<?, ?> inputMap) {
            Object deferredA2aTaskId = inputMap.get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
            if (deferredA2aTaskId != null && !String.valueOf(deferredA2aTaskId).isBlank()) {
                if (inputEvent.getMetadata() == null) {
                    inputEvent.setMetadata(new java.util.HashMap<>());
                }
                inputEvent.getMetadata().put(
                        InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID,
                        String.valueOf(deferredA2aTaskId));
            }
        }

        try {
            AgentSessionApi agentSession = toAgentSession(session);
            return controller.stream(inputEvent, agentSession, streamModes);
        } catch (BaseError e) {
            throw e;
        } catch (RuntimeException e) {
            Loggers.AGENT.error("ReActControllerAgent stream error: " + e.getMessage());
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", e.getMessage()
            );
        }
    }

    private AgentSessionApi toAgentSession(Session session) {
        if (session instanceof CockpitAgentSessionApi cockpit) {
            return cockpit;
        }
        if (session instanceof AgentSessionApi asa) {
            return asa;
        }
        return CockpitAgentSessionApi.create(session.getSessionId(), null, getCard());
    }

    private ControllerConfig mergeControllerConfig(Map<?, ?> configMap) {
        ControllerConfig merged = new CockpitControllerConfig();
        copyControllerConfig(this.config, merged);

        try {
            Map<String, PropertyDescriptor> descriptors = new java.util.HashMap<>();
            for (PropertyDescriptor descriptor : Introspector.getBeanInfo(CockpitControllerConfig.class)
                    .getPropertyDescriptors()) {
                descriptors.put(descriptor.getName(), descriptor);
            }

            for (Map.Entry<?, ?> entry : configMap.entrySet()) {
                String propertyName = String.valueOf(entry.getKey());
                PropertyDescriptor descriptor = descriptors.get(propertyName);
                if (descriptor == null || descriptor.getWriteMethod() == null) {
                    Loggers.AGENT.warning("Ignoring unknown ControllerConfig property: " + propertyName);
                    continue;
                }

                Object convertedValue = MAPPER.convertValue(entry.getValue(), descriptor.getPropertyType());
                descriptor.getWriteMethod().invoke(merged, convertedValue);
            }
        } catch (IllegalArgumentException e) {
            throw e;
        } catch (Exception e) {
            throw new IllegalArgumentException("Failed to merge ControllerConfig from map", e);
        }

        return merged;
    }

    private static void copyControllerConfig(ControllerConfig source, ControllerConfig target) {
        if (source == null) {
            return;
        }
        target.setMaxConcurrentTasks(source.getMaxConcurrentTasks());
        target.setScheduleInterval(source.getScheduleInterval());
        target.setTaskTimeout(source.getTaskTimeout());
        target.setDefaultTaskPriority(source.getDefaultTaskPriority());
        target.setEnableTaskPersistence(source.isEnableTaskPersistence());
        target.setEventQueueSize(source.getEventQueueSize());
        target.setEventTimeout(source.getEventTimeout());
        target.setEnableIntentRecognition(source.isEnableIntentRecognition());
        target.setIntentLlmId(source.getIntentLlmId());
        target.setIntentConfidenceThreshold(source.getIntentConfidenceThreshold());
        target.setIntentTypeList(source.getIntentTypeList());
        if (source instanceof CockpitControllerConfig cockpitSource
                && target instanceof CockpitControllerConfig cockpitTarget) {
            cockpitTarget.setDefaultTaskType(cockpitSource.getDefaultTaskType());
            cockpitTarget.setEnableParallelCoordination(cockpitSource.isEnableParallelCoordination());
            cockpitTarget.setEnableImmediateMatcherToolDispatch(
                    cockpitSource.isEnableImmediateMatcherToolDispatch());
            cockpitTarget.setAllowParallelSessionQueries(cockpitSource.isAllowParallelSessionQueries());
        }
    }
}
