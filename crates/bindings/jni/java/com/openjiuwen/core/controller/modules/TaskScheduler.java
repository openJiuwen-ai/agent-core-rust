/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules;

import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.jni.JniTaskScheduler;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Async task scheduler owning the scheduled executor, running-task registry, and
 * pause/cancel lifecycle.
 *
 * <p>This is a thin delegator skeleton (Phase 3c). The public surface (6-arg constructor,
 * {@code start}/{@code stop}/{@code pauseTask}/{@code cancelTask}, {@code getConfig}/
 * {@code setConfig}/{@code getSessions}/{@code getTaskManager}/{@code getTaskExecutorRegistry})
 * mirrors the vendored {@code openjiuwen_src} original so the consuming subclass
 * {@code CockpitTaskScheduler} compiles and overrides unchanged. The behavioral backing is
 * the Rust {@code TaskScheduler} via {@link JniTaskScheduler} (full behavior sink + native
 * registration lands in Phase 3d).
 *
 * <p>Until the native side is wired, {@code start}/{@code stop}/{@code pauseTask}/
 * {@code cancelTask} raise {@link UnsatisfiedLinkError}. The Cockpit subclass overrides
 * every one of these with its own implementation, so the base behavior is not exercised
 * on production paths.
 *
 * <p>Mirrors Python's {@code openjiuwen.core.controller.modules.task_scheduler.TaskScheduler}.
 */
public class TaskScheduler {

    protected final ControllerConfig config;
    protected final TaskManager taskManager;
    protected final ContextEngine contextEngine;
    protected final Object abilityManager;
    protected final EventQueue eventQueue;
    protected final BaseCard card;
    protected final TaskExecutorRegistry taskExecutorRegistry = new TaskExecutorRegistry();
    protected final Map<String, AgentSessionApi> sessions = new ConcurrentHashMap<>();
    protected final String handle;

    public TaskScheduler(
            ControllerConfig config,
            TaskManager taskManager,
            ContextEngine contextEngine,
            Object abilityManager,
            EventQueue eventQueue,
            BaseCard card) {
        this.config = config;
        this.taskManager = taskManager;
        this.contextEngine = contextEngine;
        this.abilityManager = abilityManager;
        this.eventQueue = eventQueue;
        this.card = card;
        this.handle = JniTaskScheduler.create(config);
    }

    public ControllerConfig getConfig() {
        return config;
    }

    public void setConfig(ControllerConfig config) {
        throw new UnsupportedOperationException("setConfig not exercised on production paths");
    }

    public Map<String, AgentSessionApi> getSessions() {
        return sessions;
    }

    public TaskManager getTaskManager() {
        return taskManager;
    }

    public TaskExecutorRegistry getTaskExecutorRegistry() {
        return taskExecutorRegistry;
    }

    public boolean pauseTask(String taskId) {
        return JniTaskScheduler.nativePauseTask(handle, taskId);
    }

    public boolean cancelTask(String taskId) {
        return JniTaskScheduler.nativeCancelTask(handle, taskId);
    }

    public void start() {
        JniTaskScheduler.nativeStart(handle);
    }

    public void stop() {
        JniTaskScheduler.nativeStop(handle);
    }
}
