/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner;

import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.runner.base.Result;
import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.WorkflowSessionApi;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.workflow.Workflow;
import com.openjiuwen.core.workflow.WorkflowCard;
import com.openjiuwen.core.workflow.WorkflowChunk;
import com.openjiuwen.core.workflow.WorkflowComponent;
import com.openjiuwen.core.workflow.WorkflowExecutionState;
import com.openjiuwen.core.workflow.WorkflowOutput;
import com.openjiuwen.core.workflow.WorkflowUtils;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * C39.2b {@code Runner.runWorkflow} / {@code ResourceMgr} workflow registry
 * regression (CI-safe: no model endpoint, runs in the default {@code mvn test}).
 *
 * <p>{@code Runner.runWorkflow} / {@code runWorkflowStreaming} used to be
 * BLOCKED stubs; they now resolve a workflow id (or instance), normalize the
 * session and delegate to the {@link Workflow} thin shell. These tests pin that
 * surface, plus the workflow registry behind it.
 */
class WorkflowRunnerTest {

    private static final String START = "start";
    private static final String END = "end";

    // =========================================================================
    // Runner.runWorkflow
    // =========================================================================

    @Test
    void runner_runs_a_registered_workflow_by_id() {
        AtomicReference<String> seenSession = new AtomicReference<>();
        Workflow workflow = echoWorkflow("runner-by-id", seenSession);
        try {
            Runner.resourceMgr().addWorkflow(workflow.getCard(), () -> workflow, null);

            WorkflowOutput output = Runner.runWorkflow("runner-by-id", Map.of(), "runner-session", null) instanceof WorkflowOutput w ? w : null;

            assertNotNull(output, "runWorkflow must answer the run's output");
            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
            assertEquals("runner-session", seenSession.get(),
                    "the component must see the caller's session id");
        } finally {
            workflow.close();
        }
    }

    @Test
    void runner_runs_a_workflow_instance_directly() {
        Workflow workflow = echoWorkflow("runner-direct", new AtomicReference<>());
        try {
            WorkflowOutput output = Runner.runWorkflow(workflow, Map.of(), null, null) instanceof WorkflowOutput w ? w : null;

            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
            assertNotNull(output.getResult());
        } finally {
            workflow.close();
        }
    }

    @Test
    void runner_resolves_a_versioned_workflow_key() {
        WorkflowCard card = new WorkflowCard("runner-versioned", "Versioned");
        card.setVersion("1.0.0");
        Workflow workflow = echoWorkflow(card, new AtomicReference<>());
        try {
            Runner.resourceMgr().addWorkflow(card, () -> workflow, null);

            // Registered under the base id, reachable under base id and versioned key.
            assertEquals(WorkflowUtils.generateWorkflowKey("runner-versioned", "1.0.0"),
                    "runner-versioned_1.0.0", "the key shape comes from the Rust core");
            assertNotNull(Runner.resourceMgr().getWorkflow("runner-versioned"));
            assertNotNull(Runner.resourceMgr().getWorkflow("runner-versioned_1.0.0"));

            WorkflowOutput output = Runner.runWorkflow("runner-versioned_1.0.0", Map.of(), null, null) instanceof WorkflowOutput w ? w : null;
            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
        } finally {
            workflow.close();
        }
    }

    @Test
    void runner_gives_a_null_session_a_generated_id() {
        AtomicReference<String> seenSession = new AtomicReference<>();
        Workflow workflow = echoWorkflow("runner-null-session", seenSession);
        try {
            Runner.runWorkflow(workflow, Map.of(), null, null);

            assertNotNull(seenSession.get(), "the component must receive a session view");
            assertFalse(seenSession.get().isEmpty(),
                    "a null session must be materialized, not passed as null");
        } finally {
            workflow.close();
        }
    }

    @Test
    void runner_accepts_an_agent_session() {
        AtomicReference<String> seenSession = new AtomicReference<>();
        Workflow workflow = echoWorkflow("runner-agent-session", seenSession);
        try {
            AgentSessionApi agentSession = AgentSessionApi.create("agent-session-7", null, null);

            WorkflowOutput output = Runner.runWorkflow(workflow, Map.of(), agentSession, null) instanceof WorkflowOutput w ? w : null;

            assertEquals(WorkflowExecutionState.COMPLETED, output.getState());
            assertEquals("agent-session-7", seenSession.get(),
                    "the workflow session must inherit the agent session id");
        } finally {
            workflow.close();
        }
    }

    @Test
    void runner_accepts_a_workflow_session() {
        AtomicReference<String> seenSession = new AtomicReference<>();
        Workflow workflow = echoWorkflow("runner-workflow-session", seenSession);
        try {
            WorkflowSessionApi session = new WorkflowSessionApi("workflow-session-9");

            Runner.runWorkflow(workflow, Map.of(), session, null);

            assertEquals("workflow-session-9", seenSession.get());
        } finally {
            workflow.close();
        }
    }

    @Test
    void runner_streams_a_workflow() {
        Workflow workflow = echoWorkflow("runner-stream", new AtomicReference<>());
        try {
            List<WorkflowChunk> chunks = new ArrayList<>();
            Iterator<WorkflowChunk> streamed = Runner.runWorkflowStreaming(
                    workflow, Map.of(), "runner-stream-session", null, List.of(StreamMode.OUTPUT));
            streamed.forEachRemaining(chunks::add);

            boolean sawFinal = false;
            for (WorkflowChunk chunk : chunks) {
                if (chunk instanceof OutputSchema schema
                        && "workflow_final".equals(schema.getType())) {
                    sawFinal = true;
                }
            }
            assertTrue(sawFinal, "the run must yield a workflow_final chunk, got " + chunks);
        } finally {
            workflow.close();
        }
    }

    // =========================================================================
    // Runner failure surfaces
    // =========================================================================

    @Test
    void runner_reports_an_unknown_workflow_id() {
        BaseError error = assertThrows(BaseError.class,
                () -> Runner.runWorkflow("no-such-workflow", Map.of(), null, null));
        assertEquals(StatusCode.RUNNER_RUN_AGENT_ERROR.getCode(), error.getCode());
        assertTrue(error.getMessage().contains("workflow not exist"),
                "an unregistered id must be reported, got: " + error.getMessage());
    }

    @Test
    void runner_rejects_a_non_workflow_argument() {
        assertThrows(IllegalArgumentException.class,
                () -> Runner.runWorkflow(42, Map.of(), null, null));
    }

    @Test
    void runner_rejects_an_unsupported_workflow_session() {
        Workflow workflow = echoWorkflow("runner-bad-session", new AtomicReference<>());
        try {
            assertThrows(IllegalArgumentException.class,
                    () -> Runner.runWorkflow(workflow, Map.of(), 42, null));
        } finally {
            workflow.close();
        }
    }

    // =========================================================================
    // ResourceMgr workflow registry
    // =========================================================================

    @Test
    void resource_mgr_builds_a_registered_workflow_once() {
        AtomicReference<Integer> builds = new AtomicReference<>(0);
        WorkflowCard card = new WorkflowCard("registry-lazy", "Lazy");
        List<Workflow> built = new ArrayList<>();
        try {
            Runner.resourceMgr().addWorkflow(card, () -> {
                builds.updateAndGet(n -> n + 1);
                Workflow workflow = echoWorkflow(card, new AtomicReference<>());
                built.add(workflow);
                return workflow;
            }, null);

            Object first = Runner.resourceMgr().getWorkflow("registry-lazy");
            Object second = Runner.resourceMgr().getWorkflow("registry-lazy");

            assertNotNull(first);
            assertEquals(first, second, "the instance must be cached, not rebuilt");
            assertEquals(1, builds.get(), "the supplier must run once");
        } finally {
            built.forEach(Workflow::close);
        }
    }

    @Test
    void resource_mgr_removes_a_registered_workflow() {
        Workflow workflow = echoWorkflow("registry-remove", new AtomicReference<>());
        try {
            Runner.resourceMgr().addWorkflow(workflow.getCard(), () -> workflow, null);
            assertNotNull(Runner.resourceMgr().getWorkflow("registry-remove"));

            Object removed = Runner.resourceMgr().removeWorkflow("registry-remove", null,
                    null, false);

            assertEquals(workflow, removed, "removal must answer the cached instance");
            assertNull(Runner.resourceMgr().getWorkflow("registry-remove"));
        } finally {
            workflow.close();
        }
    }

    @Test
    void resource_mgr_adds_several_workflows_at_once() {
        Workflow first = echoWorkflow("registry-batch-a", new AtomicReference<>());
        Workflow second = echoWorkflow("registry-batch-b", new AtomicReference<>());
        try {
            List<ResourceMgr.WorkflowEntry> entries = List.of(
                    new ResourceMgr.WorkflowEntry(first.getCard(), () -> first),
                    new ResourceMgr.WorkflowEntry(second.getCard(), () -> second));

            List<Result<WorkflowCard>> results = Runner.resourceMgr().addWorkflows(entries, null);

            assertEquals(2, results.size());
            for (Result<WorkflowCard> result : results) {
                assertTrue(result.isOk(), "every registration must succeed, got " + result);
            }
            assertNotNull(Runner.resourceMgr().getWorkflow("registry-batch-a"));
            assertNotNull(Runner.resourceMgr().getWorkflow("registry-batch-b"));
        } finally {
            first.close();
            second.close();
        }
    }

    @Test
    void resource_mgr_rejects_an_invalid_workflow_registration() {
        Workflow workflow = echoWorkflow("registry-invalid", new AtomicReference<>());
        try {
            BaseError noCard = assertThrows(BaseError.class,
                    () -> Runner.resourceMgr().addWorkflow(null, () -> workflow, null));
            assertEquals(StatusCode.RESOURCE_CARD_VALUE_INVALID.getCode(), noCard.getCode());

            BaseError noId = assertThrows(BaseError.class,
                    () -> Runner.resourceMgr().addWorkflow(new WorkflowCard("", "NoId"),
                            () -> workflow, null));
            assertEquals(StatusCode.RESOURCE_ID_VALUE_INVALID.getCode(), noId.getCode());

            BaseError noProvider = assertThrows(BaseError.class,
                    () -> Runner.resourceMgr().addWorkflow(workflow.getCard(), null, null));
            assertEquals(StatusCode.RESOURCE_PROVIDER_INVALID.getCode(), noProvider.getCode());

            BaseError noBatch = assertThrows(BaseError.class,
                    () -> Runner.resourceMgr().addWorkflows(List.of(), null));
            assertEquals(StatusCode.RESOURCE_PROVIDER_INVALID.getCode(), noBatch.getCode());
        } finally {
            workflow.close();
        }
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    /**
     * {@code start -> end}, where start records the session id it was given.
     */
    private static Workflow echoWorkflow(String id, AtomicReference<String> seenSession) {
        return echoWorkflow(new WorkflowCard(id, id), seenSession);
    }

    private static Workflow echoWorkflow(WorkflowCard card, AtomicReference<String> seenSession) {
        Workflow workflow = new Workflow(card);
        workflow.setStartComp(START, new WorkflowComponent() {
            @Override
            public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                if (seenSession != null && session != null) {
                    seenSession.set(session.getSessionId());
                }
                return Map.of("q", 1);
            }
        }, null);
        workflow.setEndComp(END, WorkflowComponent.of(inputs -> Map.of("done", true)), null);
        workflow.addConnection(START, END);
        return workflow;
    }
}
