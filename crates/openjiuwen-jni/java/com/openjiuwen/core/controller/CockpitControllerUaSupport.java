/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.modules.RoutingEventHandler;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskManagerState;
import com.openjiuwen.core.controller.modules.ua.NoOpUaCommitListener;
import com.openjiuwen.core.controller.modules.ua.SessionUaGate;
import com.openjiuwen.core.controller.modules.ua.UaCommitListener;
import com.openjiuwen.core.controller.modules.ua.UaGateListener;
import com.openjiuwen.core.controller.react.ReactLoop;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.HashMap;
import java.util.Map;

/**
 * UA atomicity helpers for {@link CockpitController} without modifying {@code openjiuwen_src}.
 */
public final class CockpitControllerUaSupport {

    public static final String UA_TURN_SEQ_METADATA_KEY = "ua_turn_seq";
    public static final String UA_GATE_STATE_KEY = "ua_gate_state";

    private CockpitControllerUaSupport() {
    }

    public static void wireUaAtomicity(CockpitController controller, ReactLoop reactLoop) {
        ControllerConfig config = ControllerAccess.config(controller);
        UaCommitListener listener = CockpitControllerConfigSupport.isSessionUaAtomicityEnabled(config)
                ? new UaGateListener(controller.getSessionUaGate(), config)
                : new NoOpUaCommitListener();
        if (reactLoop != null) {
            reactLoop.configureUaAtomicity(
                    CockpitControllerConfigSupport.isSessionUaAtomicityEnabled(config),
                    listener);
        }
        wireUaAtomicityToRoutingHandler(controller, controller.getSessionUaGate(), listener);
    }

    public static void wireUaAtomicityToRoutingHandler(
            CockpitController controller,
            SessionUaGate sessionUaGate,
            UaCommitListener listener) {
        if (ControllerAccess.eventHandler(controller) instanceof RoutingEventHandler routingHandler) {
            routingHandler.setSessionUaGate(sessionUaGate);
            routingHandler.setUaCommitListener(listener);
        }
    }

    public static void restoreUaGateState(CockpitController controller, AgentSessionApi session) {
        if (!CockpitControllerConfigSupport.isSessionUaAtomicityEnabled(ControllerAccess.config(controller))) {
            return;
        }
        Object controllerState = session.getState("controller");
        if (!(controllerState instanceof Map<?, ?> stateMap)) {
            return;
        }
        Object gateState = stateMap.get(UA_GATE_STATE_KEY);
        if (!(gateState instanceof Map<?, ?> map) || map.isEmpty()) {
            return;
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> blob = (Map<String, Object>) map;
        controller.getSessionUaGate().loadState(session.getSessionId(), blob);
        Loggers.CONTROLLER.info("Restored UA gate state for session {}", session.getSessionId());
    }

    public static void saveTaskManagerStateWithUaGate(CockpitController controller, AgentSessionApi session) {
        ControllerAccess.saveTaskManagerState(controller, session);
        if (!CockpitControllerConfigSupport.isSessionUaAtomicityEnabled(ControllerAccess.config(controller))) {
            return;
        }
        if (!ControllerAccess.config(controller).isEnableTaskPersistence()) {
            return;
        }
        try {
            Map<String, Object> gateState = controller.getSessionUaGate().exportState(session.getSessionId());
            if (gateState.isEmpty()) {
                return;
            }
            Object controllerState = session.getState("controller");
            Map<String, Object> merged = new HashMap<>();
            if (controllerState instanceof Map<?, ?> existing) {
                for (Map.Entry<?, ?> entry : existing.entrySet()) {
                    if (entry.getKey() instanceof String key && entry.getValue() != null) {
                        merged.put(key, entry.getValue());
                    }
                }
            } else {
                merged.put("task_manager_state", ControllerAccess.taskManager(controller).getState().toMap());
            }
            merged.put(UA_GATE_STATE_KEY, gateState);
            session.updateState(Map.of("controller", (Object) null));
            session.updateState(Map.of("controller", merged));
        } catch (Exception e) {
            Loggers.CONTROLLER.error(
                    "Failed to save UA gate state for session {}: {}",
                    session.getSessionId(),
                    e.getMessage());
        }
    }

    /**
     * Restores controller state without clearing sibling tasks when no checkpoint exists
     * (matches bbpjiuwenjava {@code Controller#restoreTaskManagerState} semantics).
     */
    @SuppressWarnings("unchecked")
    public static boolean restoreTaskManagerAndUaGate(CockpitController controller, AgentSessionApi session) {
        if (session == null) {
            return false;
        }
        Object controllerState = session.getState("controller");
        if (controllerState == null) {
            Loggers.CONTROLLER.info(
                    "No saved controller state for session {}, keeping TaskManager unchanged",
                    session.getSessionId());
            return false;
        }

        TaskManager taskManager = ControllerAccess.taskManager(controller);
        try {
            Map<String, Object> stateMap = (Map<String, Object>) controllerState;
            Object tmState = stateMap.get("task_manager_state");
            if (tmState == null) {
                Loggers.CONTROLLER.info(
                        "No task_manager_state for session {}, keeping TaskManager unchanged",
                        session.getSessionId());
                return false;
            }

            Loggers.CONTROLLER.info("Restoring TaskManager state for session {}", session.getSessionId());
            TaskManagerState taskManagerState = TaskManagerState.fromMap((Map<String, Object>) tmState);
            taskManager.loadState(taskManagerState);
            restoreUaGateState(controller, session);
            Loggers.CONTROLLER.info(
                    "Successfully restored TaskManager state: {} tasks, {} root tasks",
                    taskManagerState.getTasks().size(),
                    taskManagerState.getRootTasks().size());
            return true;
        } catch (Exception e) {
            Loggers.CONTROLLER.error(
                    "Failed to restore TaskManager state for session {}: {}, keeping TaskManager unchanged",
                    session.getSessionId(),
                    e.getMessage());
            return false;
        }
    }

    public static int resolveUaTurnSeq(Event event) {
        return resolveUaTurnSeqFromMetadata(event != null ? event.getMetadata() : null);
    }

    public static int resolveUaTurnSeq(Task task) {
        return resolveUaTurnSeqFromMetadata(task != null ? task.getMetadata() : null);
    }

    public static void stampUaTurnSeq(Event event, int uaTurnSeq) {
        if (event != null && uaTurnSeq >= 0) {
            if (event.getMetadata() == null) {
                event.setMetadata(new HashMap<>());
            }
            event.getMetadata().put(UA_TURN_SEQ_METADATA_KEY, uaTurnSeq);
        }
    }

    public static void stampUaTurnSeq(Task task, int uaTurnSeq) {
        if (task != null && uaTurnSeq >= 0) {
            if (task.getMetadata() == null) {
                task.setMetadata(new HashMap<>());
            }
            task.getMetadata().put(UA_TURN_SEQ_METADATA_KEY, uaTurnSeq);
        }
    }

    private static int resolveUaTurnSeqFromMetadata(Map<String, Object> metadata) {
        if (metadata == null) {
            return -1;
        }
        Object value = metadata.get(UA_TURN_SEQ_METADATA_KEY);
        if (value instanceof Number number) {
            return number.intValue();
        }
        return -1;
    }
}
