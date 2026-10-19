/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.workflow.Workflow;
import com.openjiuwen.core.workflow.WorkflowCard;
import com.openjiuwen.core.workflow.WorkflowComponent;
import com.openjiuwen.core.workflow.WorkflowExecutionState;
import com.openjiuwen.core.workflow.WorkflowOutput;
import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * C39.2b regression for the ability manager's workflow arm (CI-safe: no model
 * endpoint, runs in the default {@code mvn test}).
 *
 * <p>A {@code WorkflowCard} registered as an ability used to be refused with
 * "not yet ported to agent-core-rust"; now the arm dispatches to
 * {@code Runner.runWorkflow}, so a workflow reached as a tool really runs.
 */
class AbilityManagerWorkflowArmTest {

    @Test
    void a_registered_workflow_ability_runs_as_a_tool() {
        WorkflowCard card = new WorkflowCard("ability-wf", "ability_wf");
        AtomicReference<String> seenSession = new AtomicReference<>();
        Workflow workflow = echoWorkflow(card, seenSession);
        try {
            Runner.resourceMgr().addWorkflow(card, () -> workflow, null);
            AbilityManager manager = new AbilityManager();
            manager.add(card);

            AbilityManager.ToolExecutionEntry entry = manager.executeSingleToolCall(
                    new ToolCall("call-1", "function", "ability_wf", "{}", 0), null, null);

            assertNotNull(entry, "the tool call must answer an entry");
            assertTrue(entry.result() instanceof WorkflowOutput,
                    "the arm must answer the run's output, got " + entry.result());
            assertEquals(WorkflowExecutionState.COMPLETED,
                    ((WorkflowOutput) entry.result()).getState());
            assertNotNull(seenSession.get(), "the component must receive a session view");
        } finally {
            workflow.close();
        }
    }

    @Test
    void an_unregistered_workflow_ability_reports_an_execution_error() {
        WorkflowCard card = new WorkflowCard("ability-wf-missing", "ability_wf_missing");
        AbilityManager manager = new AbilityManager();
        manager.add(card);

        AbilityExecutionError error = assertThrows(AbilityExecutionError.class,
                () -> manager.executeSingleToolCall(
                        new ToolCall("call-2", "function", "ability_wf_missing", "{}", 0), null, null));

        assertTrue(error.getMessage().contains("Workflow execution error"),
                "the miss must be reported as a workflow execution error, got: " + error.getMessage());
    }

    /** {@code start -> end}; start records the session id it was handed. */
    private static Workflow echoWorkflow(WorkflowCard card, AtomicReference<String> seenSession) {
        Workflow workflow = new Workflow(card);
        workflow.setStartComp("start", new WorkflowComponent() {
            @Override
            public Object invoke(Object inputs, com.openjiuwen.core.session.WorkflowSessionApi session,
                                 com.openjiuwen.core.context.ModelContext context) {
                if (session != null) {
                    seenSession.set(session.getSessionId());
                }
                return Map.of("q", 1);
            }
        }, null);
        workflow.setEndComp("end", WorkflowComponent.of(inputs -> Map.of("done", true)), null);
        workflow.addConnection("start", "end");
        return workflow;
    }
}
