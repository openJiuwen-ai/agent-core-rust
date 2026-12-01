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

/**
 * 同包内访问 {@link Controller} 的内部状态（供 duplexagent 覆写路径使用）。
 *
 * <p>这些成员在 {@link Controller} 中是包级可见的，直接访问即可；
 * 不再使用反射提升可访问性，避免「更改可访问性有安全风险」。
 */
public final class ControllerAccess {

    private ControllerAccess() {
    }

    /** 并行组件装配参数。 */
    public record ParallelComponents(Controller controller, BaseCard card, ControllerConfig config,
            Object abilityManager, ContextEngine contextEngine, TaskManager taskManager,
            EventQueue eventQueue, TaskScheduler taskScheduler) {
    }

    /**
     * 装配并行组件所需的 Controller 内部状态，并把 started 复位。
     *
     * @param components 组件集合
     */
    public static void initParallelComponents(ParallelComponents components) {
        Controller controller = components.controller();
        controller.card = components.card();
        controller.config = components.config();
        controller.abilityManager = components.abilityManager();
        controller.contextEngine = components.contextEngine();
        controller.taskManager = components.taskManager();
        controller.eventQueue = components.eventQueue();
        controller.taskScheduler = components.taskScheduler();
        controller.started = false;
    }

    /**
     * @param controller 目标控制器
     * @return 控制器持有的卡片，未装配时为 null
     */
    public static BaseCard card(Controller controller) {
        return controller.card;
    }

    /**
     * @param controller 目标控制器
     * @return 控制器配置，未装配时为 null
     */
    public static ControllerConfig config(Controller controller) {
        return controller.config;
    }

    /**
     * @param controller 目标控制器
     * @return 任务管理器，未装配时为 null
     */
    public static TaskManager taskManager(Controller controller) {
        return controller.taskManager;
    }

    /**
     * @param controller 目标控制器
     * @return 事件队列，未装配时为 null
     */
    public static EventQueue eventQueue(Controller controller) {
        return controller.eventQueue;
    }

    /**
     * @param controller 目标控制器
     * @return 任务调度器，未装配时为 null
     */
    public static TaskScheduler taskScheduler(Controller controller) {
        return controller.taskScheduler;
    }

    /**
     * @param controller 目标控制器
     * @return 事件处理器，未装配时为 null
     */
    public static EventHandler eventHandler(Controller controller) {
        return controller.eventHandler;
    }

    /**
     * @param controller 目标控制器
     * @return 控制器是否已启动
     */
    public static boolean started(Controller controller) {
        return controller.started;
    }

    /**
     * @param controller 目标控制器
     * @param started 新的启动状态
     */
    public static void setStarted(Controller controller, boolean started) {
        controller.started = started;
    }

    /**
     * @param controller 目标控制器
     * @param session 会话
     * @return 是否恢复出任务管理器状态
     */
    public static boolean restoreTaskManagerState(Controller controller, AgentSessionApi session) {
        return controller.restoreTaskManagerState(session);
    }

    /**
     * @param controller 目标控制器
     * @param session 会话
     */
    public static void saveTaskManagerState(Controller controller, AgentSessionApi session) {
        controller.saveTaskManagerState(session);
    }

    /**
     * @param controller 目标控制器
     * @param session 会话
     */
    public static void emitCompletionSignalIfIdle(Controller controller, AgentSessionApi session) {
        controller.emitCompletionSignalIfIdle(session);
    }
}
