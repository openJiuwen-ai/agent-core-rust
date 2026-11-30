/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.session.WorkflowSessionApi;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Function;
import java.util.function.Predicate;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * C39.2a Java thin shell regression (CI-safe: no model endpoint, runs in the
 * default {@code mvn test}). Drives {@link Workflow} the way a Java caller does
 * — build a graph out of ordinary Java objects, then {@code invoke} / {@code stream}
 * / {@code draw} — over the Rust engine behind {@code JniWorkflow}.
 *
 * <p>The raw bridge is pinned by {@code com.openjiuwen.jni.JniWorkflowEngineTest};
 * these tests pin the shell above it: the component / router adaptation, the
 * session view a component receives, and the failure surfaces.
 */
class WorkflowShellTest {

    private static final String START = "start";
    private static final String MIDDLE = "middle";
    private static final String LEFT = "left";
    private static final String RIGHT = "right";
    private static final String END = "end";

    // =========================================================================
    // Run
    // =========================================================================

    @Test
    void a_java_component_graph_runs_end_to_end() {
        AtomicReference<Object> middleSaw = new AtomicReference<>();
        AtomicReference<Object> endSaw = new AtomicReference<>();
        try (Workflow workflow = branchingWorkflow(middleSaw, endSaw)) {
            WorkflowOutput output = workflow.invoke(Map.of(), "shell-session", null);

            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
            assertNotNull(output.getResult(), "a completed run answers a result");
            @SuppressWarnings("unchecked")
            Map<String, Object> result = (Map<String, Object>) output.getResult();
            assertEquals(Map.of("picked", LEFT), result.get("final"),
                    "the left branch must win, got " + result);

            // The engine projected `${start.q}` into middle's inputs.
            assertEquals(Map.of("q", 7), middleSaw.get());
            // ...and the surviving branch's output reached end.
            assertEquals(Map.of("picked", LEFT), endSaw.get());
        }
    }

    @Test
    void a_component_sees_the_run_session() {
        AtomicReference<WorkflowSessionApi> seen = new AtomicReference<>();
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-session-wf", "Session"))) {
            workflow.setStartComp(START, new WorkflowComponent() {
                @Override
                public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                    seen.set(session);
                    return Map.of("q", 7);
                }
            }, null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
            workflow.addConnection(START, END);

            workflow.invoke(Map.of(), "session-42", null);

            assertNotNull(seen.get(), "the component must receive a session view");
            assertEquals("session-42", seen.get().getSessionId());
        }
    }

    @Test
    void a_run_without_a_session_gives_the_component_a_generated_id() {
        AtomicReference<String> seen = new AtomicReference<>();
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-generated-wf", "Generated"))) {
            workflow.setStartComp(START, new WorkflowComponent() {
                @Override
                public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                    seen.set(session.getSessionId());
                    return Map.of("q", 1);
                }
            }, null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
            workflow.addConnection(START, END);

            workflow.invoke(Map.of(), null, null);

            assertNotNull(seen.get(), "the component must receive a session view");
            assertFalse(seen.get().isEmpty(), "a null session must be materialized, not passed as null");
        }
    }

    @Test
    void a_router_may_select_several_targets() {
        List<String> ran = new ArrayList<>();
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-fanout-wf", "Fanout"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.addWorkflowComp(LEFT, new WorkflowComponent() {
                @Override
                public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                    ran.add(LEFT);
                    return Map.of("picked", LEFT);
                }
            }, null);
            workflow.addWorkflowComp(RIGHT, new WorkflowComponent() {
                @Override
                public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                    ran.add(RIGHT);
                    return Map.of("picked", RIGHT);
                }
            }, null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("done", true)), null);

            // A plain function router answering a list of targets.
            workflow.addConditionalConnection(START, (Function<Object, Object>)
                    sourceOutput -> List.of(LEFT, RIGHT));
            workflow.addConnection(LEFT, END);
            workflow.addConnection(RIGHT, END);

            WorkflowOutput output = workflow.invoke(Map.of(), null, null);

            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
            assertEquals(2, ran.size(), "both selected targets must run, got " + ran);
            assertTrue(ran.contains(LEFT) && ran.contains(RIGHT), "got " + ran);
        }
    }

    @Test
    void a_branch_router_picks_the_first_matching_branch() {
        AtomicReference<String> taken = new AtomicReference<>();
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-branch-wf", "Branch"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.addWorkflowComp(LEFT, new WorkflowComponent() {
                @Override
                public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                    taken.set(LEFT);
                    return Map.of("picked", LEFT);
                }
            }, null);
            workflow.addWorkflowComp(RIGHT, new WorkflowComponent() {
                @Override
                public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                    taken.set(RIGHT);
                    return Map.of("picked", RIGHT);
                }
            }, null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("done", true)), null);

            BranchRouter router = new BranchRouter();
            // The first branch never matches the start node's output; the second always does.
            router.addBranch((Predicate<Object>) sourceOutput -> false, LEFT, "left");
            router.addBranch((Predicate<Object>) sourceOutput -> true, RIGHT, "right");
            workflow.addConditionalConnection(START, router);
            workflow.addConnection(LEFT, END);
            workflow.addConnection(RIGHT, END);

            WorkflowOutput output = workflow.invoke(Map.of(), null, null);

            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
            assertEquals(RIGHT, taken.get(), "the first matching branch must win");
        }
    }

    @Test
    void stream_yields_the_final_chunk() {
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-stream-wf", "Stream"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("final", true)),
                    Map.of("q", "${start.q}"));
            workflow.addConnection(START, END);

            List<WorkflowChunk> chunks = new ArrayList<>();
            Iterator<WorkflowChunk> streamed = workflow.stream(Map.of(), null, null,
                    List.of(StreamMode.OUTPUT));
            streamed.forEachRemaining(chunks::add);

            boolean sawFinal = false;
            for (WorkflowChunk chunk : chunks) {
                if (chunk instanceof OutputSchema schema && "workflow_final".equals(schema.getType())) {
                    sawFinal = true;
                }
            }
            assertTrue(sawFinal, "the run must yield a workflow_final chunk, got " + chunks);
        }
    }

    @Test
    void draw_answers_mermaid_source_or_the_empty_string() {
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-draw-wf", "Draw"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
            workflow.addConnection(START, END);

            String drawn = workflow.draw("Shell Draw");

            assertNotNull(drawn, "draw must answer source or an empty string");
            if (!drawn.isEmpty()) {
                assertTrue(drawn.contains("flowchart"), "a drawn diagram must be mermaid: " + drawn);
                assertTrue(drawn.contains(START) && drawn.contains(END),
                        "the diagram must name the nodes: " + drawn);
            }
        }
    }

    // =========================================================================
    // Failure surfaces
    // =========================================================================

    @Test
    void a_closed_workflow_answers_an_unknown_handle() {
        Workflow workflow = new Workflow(new WorkflowCard("shell-closed-wf", "Closed"));
        workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
        workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
        workflow.addConnection(START, END);
        workflow.close();

        BaseError error = assertThrows(BaseError.class, () -> workflow.invoke(Map.of(), null, null));
        assertEquals(StatusCode.WORKFLOW_EXECUTION_ERROR.getCode(), error.getCode());
        assertTrue(error.getMessage().contains("unknown workflow handle"),
                "a released handle must be reported as unknown, got: " + error.getMessage());

        workflow.close(); // idempotent
    }

    @Test
    void an_unsupported_session_type_is_rejected() {
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-bad-session-wf", "BadSession"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
            workflow.addConnection(START, END);

            BaseError error = assertThrows(BaseError.class,
                    () -> workflow.invoke(Map.of(), 42, null));
            assertEquals(StatusCode.WORKFLOW_EXECUTE_SESSION_INVALID.getCode(), error.getCode());
        }
    }

    @Test
    void an_unsupported_component_is_rejected() {
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-bad-comp-wf", "BadComp"))) {
            BaseError error = assertThrows(BaseError.class,
                    () -> workflow.setStartComp(START, new Object(), null));
            assertEquals(StatusCode.WORKFLOW_COMPONENT_ABILITY_INVALID.getCode(), error.getCode());
        }
    }

    @Test
    void a_sub_workflow_run_is_refused() {
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-sub-wf", "Sub"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
            workflow.addConnection(START, END);

            assertThrows(UnsupportedOperationException.class,
                    () -> workflow.invoke(Map.of(), null, null, true));
        }
    }

    @Test
    void draw_refuses_a_format_other_than_mermaid() {
        try (Workflow workflow = new Workflow(new WorkflowCard("shell-png-wf", "Png"))) {
            workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 1)), null);
            workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("ok", true)), null);
            workflow.addConnection(START, END);

            assertThrows(UnsupportedOperationException.class,
                    () -> workflow.draw("Title", "png", false));
        }
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    /**
     * The graph the raw bridge is pinned with, built through the shell:
     * {@code start -> middle -?(left|right)-> end}, with middle's inputs
     * projected from start's output and end's from the taken branch. The routing
     * function is handed the source node's own output.
     */
    private static Workflow branchingWorkflow(AtomicReference<Object> middleSaw,
                                              AtomicReference<Object> endSaw) {
        Workflow workflow = new Workflow(new WorkflowCard("shell-wf", "Shell"));
        workflow.setStartComp(START, WorkflowComponent.of(inputs -> Map.of("q", 7)), null);
        workflow.addWorkflowComp(MIDDLE, new WorkflowComponent() {
            @Override
            public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                middleSaw.set(inputs);
                return Map.of("branch", LEFT);
            }
        }, Map.of("q", "${start.q}"));
        workflow.addWorkflowComp(LEFT, WorkflowComponent.of(inputs -> Map.of("picked", LEFT)), null);
        workflow.addWorkflowComp(RIGHT, WorkflowComponent.of(inputs -> Map.of("picked", RIGHT)), null);
        workflow.setEndComp(END, new WorkflowComponent() {
            @Override
            public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                endSaw.set(inputs);
                return Map.of("final", inputs);
            }
        }, Map.of("picked", "${left.picked}"));

        workflow.addConnection(START, MIDDLE);
        workflow.addConditionalConnection(MIDDLE, (Function<Object, Object>) sourceOutput ->
                String.valueOf(sourceOutput).contains(LEFT) ? LEFT : RIGHT);
        workflow.addConnection(LEFT, END);
        workflow.addConnection(RIGHT, END);
        return workflow;
    }
}
