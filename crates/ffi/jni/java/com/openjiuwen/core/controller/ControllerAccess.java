/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller;

import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskScheduler;
import com.openjiuwen.core.session.AgentSessionApi;

import java.lang.reflect.Field;
import java.lang.reflect.Method;

/**
 * Reflection access to package-private {@link Controller} internals for duplexagent overrides.
 */
public final class ControllerAccess {

    private static final Field CARD = field(Controller.class, "card");
    private static final Field CONFIG = field(Controller.class, "config");
    private static final Field ABILITY_MANAGER = field(Controller.class, "abilityManager");
    private static final Field CONTEXT_ENGINE = field(Controller.class, "contextEngine");
    private static final Field TASK_MANAGER = field(Controller.class, "taskManager");
    private static final Field EVENT_QUEUE = field(Controller.class, "eventQueue");
    private static final Field TASK_SCHEDULER = field(Controller.class, "taskScheduler");
    private static final Field EVENT_HANDLER = field(Controller.class, "eventHandler");
    private static final Field STARTED = field(Controller.class, "started");
    private static final Method RESTORE_TASK_MANAGER_STATE =
            method(Controller.class, "restoreTaskManagerState", AgentSessionApi.class);
    private static final Method SAVE_TASK_MANAGER_STATE =
            method(Controller.class, "saveTaskManagerState", AgentSessionApi.class);
    private static final Method EMIT_COMPLETION_SIGNAL_IF_IDLE =
            method(Controller.class, "emitCompletionSignalIfIdle", AgentSessionApi.class);

    private ControllerAccess() {
    }

    /** 并行组件装配参数。 */
    public record ParallelComponents(Controller controller, BaseCard card, ControllerConfig config,
            Object abilityManager, ContextEngine contextEngine, TaskManager taskManager,
            EventQueue eventQueue, TaskScheduler taskScheduler) {
    }

    public static void initParallelComponents(ParallelComponents components) {
        Controller controller = components.controller();
        BaseCard card = components.card();
        ControllerConfig config = components.config();
        Object abilityManager = components.abilityManager();
        ContextEngine contextEngine = components.contextEngine();
        TaskManager taskManager = components.taskManager();
        EventQueue eventQueue = components.eventQueue();
        TaskScheduler taskScheduler = components.taskScheduler();
        set(controller, CARD, card);
        set(controller, CONFIG, config);
        set(controller, ABILITY_MANAGER, abilityManager);
        set(controller, CONTEXT_ENGINE, contextEngine);
        set(controller, TASK_MANAGER, taskManager);
        set(controller, EVENT_QUEUE, eventQueue);
        set(controller, TASK_SCHEDULER, taskScheduler);
        set(controller, STARTED, false);
    }

    public static BaseCard card(Controller controller) {
        return get(controller, CARD) instanceof BaseCard x ? x : null;
    }

    public static ControllerConfig config(Controller controller) {
        return get(controller, CONFIG) instanceof ControllerConfig x ? x : null;
    }

    public static TaskManager taskManager(Controller controller) {
        return get(controller, TASK_MANAGER) instanceof TaskManager x ? x : null;
    }

    public static EventQueue eventQueue(Controller controller) {
        return get(controller, EVENT_QUEUE) instanceof EventQueue x ? x : null;
    }

    public static TaskScheduler taskScheduler(Controller controller) {
        return get(controller, TASK_SCHEDULER) instanceof TaskScheduler x ? x : null;
    }

    public static EventHandler eventHandler(Controller controller) {
        return get(controller, EVENT_HANDLER) instanceof EventHandler x ? x : null;
    }

    public static boolean started(Controller controller) {
        return (boolean) get(controller, STARTED);
    }

    public static void setStarted(Controller controller, boolean started) {
        set(controller, STARTED, started);
    }

    public static boolean restoreTaskManagerState(Controller controller, AgentSessionApi session) {
        try {
            return (boolean) RESTORE_TASK_MANAGER_STATE.invoke(controller, session);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Failed to restore TaskManager state", e);
        }
    }

    public static void saveTaskManagerState(Controller controller, AgentSessionApi session) {
        try {
            SAVE_TASK_MANAGER_STATE.invoke(controller, session);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Failed to save TaskManager state", e);
        }
    }

    public static void emitCompletionSignalIfIdle(Controller controller, AgentSessionApi session) {
        try {
            EMIT_COMPLETION_SIGNAL_IF_IDLE.invoke(controller, session);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Failed to emit completion signal", e);
        }
    }

    private static Field field(Class<?> type, String name) {
        try {
            Field field = type.getDeclaredField(name);
            field.setAccessible(true);
            return field;
        } catch (NoSuchFieldException e) {
            throw new IllegalStateException("Missing Controller field: " + name, e);
        }
    }

    private static Method method(Class<?> type, String name, Class<?>... parameterTypes) {
        try {
            Method method = type.getDeclaredMethod(name, parameterTypes);
            method.setAccessible(true);
            return method;
        } catch (NoSuchMethodException e) {
            throw new IllegalStateException("Missing Controller method: " + name, e);
        }
    }

    private static Object get(Controller controller, Field field) {
        try {
            return field.get(controller);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException("Failed to read Controller field", e);
        }
    }

    private static void set(Controller controller, Field field, Object value) {
        try {
            field.set(controller, value);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException("Failed to write Controller field", e);
        }
    }
}
