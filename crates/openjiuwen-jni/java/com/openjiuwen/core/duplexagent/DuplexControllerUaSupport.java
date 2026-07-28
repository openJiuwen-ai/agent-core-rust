/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.ControllerAccess;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.duplexagent.base.UaTurnSeqSupport;
import com.openjiuwen.core.duplexagent.scheduler.RoutingEventHandler;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.modules.TaskManagerState;
import com.openjiuwen.core.duplexagent.ua.NoOpUaCommitListener;
import com.openjiuwen.core.duplexagent.ua.SessionUaGate;
import com.openjiuwen.core.duplexagent.ua.UaCommitHelper;
import com.openjiuwen.core.duplexagent.ua.UaCommitListener;
import com.openjiuwen.core.duplexagent.ua.UaGateListener;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.HashMap;
import java.util.Map;

/**
 * UA atomicity wiring for {@link DuplexController} (assembly helpers).
 * <p>
 * Turn-seq metadata stamp/resolve live in {@link UaTurnSeqSupport} so scheduler/react
 * need not depend on this root class for those helpers.
 */
public final class DuplexControllerUaSupport {

    /** @deprecated use {@link UaTurnSeqSupport#UA_TURN_SEQ_METADATA_KEY} */
    @Deprecated
    public static final String UA_TURN_SEQ_METADATA_KEY = UaTurnSeqSupport.UA_TURN_SEQ_METADATA_KEY;
    public static final String UA_GATE_STATE_KEY = "ua_gate_state";

    private DuplexControllerUaSupport() {
    }

    public static void wireUaAtomicity(DuplexController controller, ReactLoop reactLoop) {
        ControllerConfig config = ControllerAccess.config(controller);
        UaCommitListener listener = DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config)
                ? new UaGateListener(controller.getSessionUaGate(), config)
                : new NoOpUaCommitListener();
        if (reactLoop != null) {
            reactLoop.configureUaAtomicity(
                    DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config),
                    listener);
        }
        wireCheckpointPersist(config);
        wireUaAtomicityToRoutingHandler(controller, controller.getSessionUaGate(), listener);
    }

    /**
     * Persist shared-buffer CHECKPOINT-COMMIT into session state when parallel same-session
     * (or matcher parallel coordination) can race with {@code createContext} reloads.
     */
    public static void wireCheckpointPersist(ControllerConfig config) {
        boolean enabled = DuplexControllerConfigSupport.isParallelSessionQueriesEnabled(config)
                || DuplexControllerConfigSupport.isParallelCoordinationEnabled(config);
        UaCommitHelper.setCheckpointPersistEnabled(enabled);
    }

    public static void wireUaAtomicityToRoutingHandler(
            DuplexController controller,
            SessionUaGate sessionUaGate,
            UaCommitListener listener) {
        if (ControllerAccess.eventHandler(controller) instanceof RoutingEventHandler routingHandler) {
            routingHandler.setSessionUaGate(sessionUaGate);
            routingHandler.setUaCommitListener(listener);
        }
    }

    public static void restoreUaGateState(DuplexController controller, AgentSessionApi session) {
        if (!DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(ControllerAccess.config(controller))) {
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

    public static void saveTaskManagerStateWithUaGate(DuplexController controller, AgentSessionApi session) {
        ControllerAccess.saveTaskManagerState(controller, session);
        if (!DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(ControllerAccess.config(controller))) {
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
    public static boolean restoreTaskManagerAndUaGate(DuplexController controller, AgentSessionApi session) {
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
        return UaTurnSeqSupport.resolveUaTurnSeq(event);
    }

    public static int resolveUaTurnSeq(Task task) {
        return UaTurnSeqSupport.resolveUaTurnSeq(task);
    }

    public static void stampUaTurnSeq(Event event, int uaTurnSeq) {
        UaTurnSeqSupport.stampUaTurnSeq(event, uaTurnSeq);
    }

    public static void stampUaTurnSeq(Task task, int uaTurnSeq) {
        UaTurnSeqSupport.stampUaTurnSeq(task, uaTurnSeq);
    }
}
