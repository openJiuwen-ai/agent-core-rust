/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.controller.Controller;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ConcurrentContextEngine;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.scheduler.RoutingEventHandler;
import com.openjiuwen.core.duplexagent.react.BackgroundCompletionPolicy;
import com.openjiuwen.core.duplexagent.react.ReActTaskExecutor;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.duplexagent.schema.InFlightPlaceholderFormatter;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.ControllerOutputConverter;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;

import java.beans.Introspector;
import java.beans.PropertyDescriptor;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;

/**
 * ReAct controller agent with Matcher routing and {@link ReactLoop} task execution.
 */
public class ReActControllerAgent extends BaseAgent implements DuplexHostAgent {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final DuplexAbilityManager duplexAbilityManager = new DuplexAbilityManager();
    private ControllerConfig config;
    private final DuplexController controller;
    private final ConcurrentContextEngine contextEngine;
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
        this.config = new DuplexControllerConfig();
        ContextEngineConfig engineConfig = contextEngineConfig != null
                ? contextEngineConfig
                : ContextEngineConfig.builder().build();
        this.contextEngine = new ConcurrentContextEngine(engineConfig);
        applySharedBufferLockFlag();
        this.controller = new DuplexController();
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

    protected void configureMatchers(DuplexController controller) {
    }

    @Override
    public AbilityManager getAbilityManager() {
        return duplexAbilityManager;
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
        applySharedBufferLockFlag();
        controller.wireUaAtomicity(reactLoop);
        return this;
    }

    /** Resolve controller config and push the lock flag into context (no config object leak). */
    private void applySharedBufferLockFlag() {
        contextEngine.setSharedBufferLockEnabled(
                DuplexControllerConfigSupport.isSessionSharedBufferLockEnabled(this.config));
    }

    @Override
    public Object getConfig() {
        return config;
    }

    public DuplexController getController() {
        return controller;
    }

    @Override
    public DuplexControllerApi getDuplexController() {
        return controller;
    }

    @Override
    public InFlightPlaceholderFormatter getInFlightPlaceholderFormatter() {
        if (runtimeConfig != null && runtimeConfig.getInFlightPlaceholderFormatter() != null) {
            return runtimeConfig.getInFlightPlaceholderFormatter();
        }
        return InFlightPlaceholderFormatter.DEFAULT;
    }

    @Override
    public boolean publishBackgroundCompletionAsAsyncSummary() {
        BackgroundCompletionPolicy.ResultDelivery delivery =
                BackgroundCompletionPolicy.DEFAULT.getResultDelivery();
        if (runtimeConfig != null && runtimeConfig.getBackgroundCompletionPolicy() != null) {
            delivery = runtimeConfig.getBackgroundCompletionPolicy().getResultDelivery();
        }
        return delivery == BackgroundCompletionPolicy.ResultDelivery.ASYNC_SUMMARY;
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
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            return taskSession;
        }
        if (session instanceof AgentSessionApi asa) {
            return asa;
        }
        return TaskScopedAgentSessionApi.create(session.getSessionId(), null, getCard());
    }

    private ControllerConfig mergeControllerConfig(Map<?, ?> configMap) {
        ControllerConfig merged = new DuplexControllerConfig();
        copyControllerConfig(this.config, merged);

        try {
            Map<String, PropertyDescriptor> descriptors = new java.util.HashMap<>();
            for (PropertyDescriptor descriptor : Introspector.getBeanInfo(DuplexControllerConfig.class)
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
        if (source instanceof DuplexControllerConfig duplexSource
                && target instanceof DuplexControllerConfig duplexTarget) {
            duplexTarget.setDefaultTaskType(duplexSource.getDefaultTaskType());
            duplexTarget.setEnableParallelCoordination(duplexSource.isEnableParallelCoordination());
            duplexTarget.setEnableImmediateMatcherToolDispatch(
                    duplexSource.isEnableImmediateMatcherToolDispatch());
            duplexTarget.setAllowParallelSessionQueries(duplexSource.isAllowParallelSessionQueries());
        }
    }
}

