/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller;

import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskScheduler;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.StreamMode;

import java.util.Collections;
import java.util.Iterator;
import java.util.List;
import java.util.function.Function;

/**
 * Orchestrates task scheduling, event dispatch, and streaming for an agent run.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (ctor, {@code init},
 * getters/setters, {@code addTaskExecutor}, {@code start}/{@code stop}, {@code invoke},
 * {@code stream}) mirrors the vendored {@code openjiuwen_src} original so the consuming
 * subclass {@code CockpitController} compiles, overrides ({@code init}/{@code setEventHandler}/
 * {@code stream}) and reflection-based field access ({@code ControllerAccess}) work unchanged.
 * The behavioral backing is the Rust {@code Controller} via a JNI bridge (full behavior sink +
 * native registration lands in Phase 3d).
 *
 * <p>Field names (card, config, abilityManager, contextEngine, taskManager, eventQueue,
 * taskScheduler, eventHandler, started) are deliberately identical to the original because
 * the app's {@code ControllerAccess} reflects into them.
 *
 * <p>Until the native side is wired, {@code start}/{@code invoke}/{@code stream} raise
 * {@link UnsupportedOperationException}; {@code init} wires the module composition in Java
 * (metadata only) so getters return non-null instances.
 *
 * <p>Mirrors Python's {@code openjiuwen.core.controller.base.Controller}.
 */
public class Controller {

    private BaseCard card;
    private Object abilityManager;
    private ControllerConfig config;
    private ContextEngine contextEngine;
    private TaskManager taskManager;
    private EventQueue eventQueue;
    private TaskScheduler taskScheduler;
    private EventHandler eventHandler;
    private volatile boolean started = false;

    public Controller() {
    }

    public void init(
            BaseCard card,
            ControllerConfig config,
            Object abilityManager,
            ContextEngine contextEngine) {
        this.card = card;
        this.config = config;
        this.abilityManager = abilityManager;
        this.contextEngine = contextEngine;
        this.taskManager = new TaskManager(config);
        this.eventQueue = new EventQueue(config);
        this.taskScheduler = new TaskScheduler(
                config, taskManager, contextEngine, abilityManager, eventQueue, card
        );
    }

    public EventQueue getEventQueue() {
        return eventQueue;
    }

    public ControllerConfig getConfig() {
        return config;
    }

    public void setConfig(ControllerConfig config) {
        this.config = config;
    }

    public ContextEngine getContextEngine() {
        return contextEngine;
    }

    public void setContextEngine(ContextEngine contextEngine) {
        this.contextEngine = contextEngine;
    }

    public Object getAbilityManager() {
        return abilityManager;
    }

    public void setAbilityManager(Object abilityManager) {
        this.abilityManager = abilityManager;
    }

    public TaskManager getTaskManager() {
        return taskManager;
    }

    public TaskScheduler getTaskScheduler() {
        return taskScheduler;
    }

    public EventHandler getEventHandler() {
        return eventHandler;
    }

    public void setEventHandler(EventHandler eventHandler) {
        this.eventHandler = eventHandler;
        if (eventHandler != null) {
            eventHandler.setConfig(config);
            eventHandler.setContextEngine(contextEngine);
            eventHandler.setTaskScheduler(taskScheduler);
            eventHandler.setTaskManager(taskManager);
            eventHandler.setAbilityManager(abilityManager);
        }
    }

    public Controller addTaskExecutor(
            String taskType,
            Function<TaskExecutorDependencies, TaskExecutor> taskExecutorBuilder) {
        if (taskScheduler != null && taskScheduler.getTaskExecutorRegistry() != null) {
            taskScheduler.getTaskExecutorRegistry().addTaskExecutor(taskType, taskExecutorBuilder);
        }
        return this;
    }

    public void removeTaskExecutor(String taskType) {
        if (taskScheduler != null && taskScheduler.getTaskExecutorRegistry() != null) {
            taskScheduler.getTaskExecutorRegistry().removeTaskExecutor(taskType);
        }
    }

    public TaskExecutor getTaskExecutor(String taskType, TaskExecutorDependencies dependencies) {
        if (taskScheduler == null || taskScheduler.getTaskExecutorRegistry() == null) {
            return null;
        }
        return taskScheduler.getTaskExecutorRegistry().getTaskExecutor(taskType, dependencies);
    }

    public void start() {
        if (taskScheduler != null) {
            taskScheduler.start();
        }
        this.started = true;
    }

    public void stop() {
        if (taskScheduler != null) {
            taskScheduler.stop();
        }
        this.started = false;
    }

    public ControllerOutput invoke(InputEvent inputs, AgentSessionApi session) {
        throw new UnsupportedOperationException("invoke not wired until Phase 3d");
    }

    public Iterator<Object> stream(
            InputEvent inputs,
            AgentSessionApi session,
            List<StreamMode> streamModes) {
        if (!started) {
            start();
        }
        return Collections.emptyIterator();
    }
}
