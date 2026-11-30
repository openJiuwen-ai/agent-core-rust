/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import org.junit.jupiter.api.Test;

import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * C39.1 workflow-engine bridge regression (CI-safe: no model endpoint, runs in
 * the default {@code mvn test}). Drives the raw JNI surface behind
 * {@code com.openjiuwen.core.workflow.Workflow}: build a graph call by call
 * (start / two ordinary nodes / end, a data edge, and a conditional edge over a
 * Java {@link JniWorkflowRouter}), then run it through
 * {@link JniWorkflow#nativeInvoke} and {@link JniWorkflow#nativeStream}.
 *
 * <p>The Java thin shell ({@code com.openjiuwen.core.workflow.Workflow}) is
 * C39.2; these tests pin the contract that shell will delegate to, so a bridge
 * regression is caught here rather than two layers up.
 *
 * <p>Inputs are projected by the engine from the declared {@code inputs_schema}
 * (divergence 2 in {@code jni_workflow.rs}), and the router sees the source
 * node's recorded output rather than a session (divergence 3) — both are
 * asserted below.
 */
class JniWorkflowEngineTest {

    /** A builder call answers {@code "ok"} or an error object. */
    private static void ok(String what, String result) {
        assertEquals("ok", result, what + " must answer ok");
    }

    @Test
    void a_built_graph_runs_end_to_end_through_the_java_callbacks() {
        long handle = JniWorkflow.nativeCreate(
                "{\"id\":\"java-wf\",\"name\":\"Engine Test\"}");
        assertTrue(handle > 0, "nativeCreate must answer a handle, got " + handle);
        try {
            AtomicReference<String> middleSaw = new AtomicReference<>();
            AtomicReference<String> endSaw = new AtomicReference<>();

            AtomicReference<String> routerSaw = new AtomicReference<>();
            buildGraph(handle, middleSaw, endSaw, routerSaw);

            String result = JniWorkflow.nativeInvoke(handle, "{}", "");
            assertNotNull(result, "nativeInvoke must answer a JSON string");
            assertTrue(result.contains("\"state\":\"COMPLETED\""),
                    "run must complete, got: " + result);
            assertTrue(result.contains("\"final\":{\"picked\":\"left\"}"),
                    "the left branch must win, got: " + result);

            // The engine projected `${start.q}` into middle's inputs, so the
            // start node's output reached the second node.
            assertEquals("{\"q\":7}", middleSaw.get(),
                    "middle must see the projected start output");
            // The router was handed the source node's own output (divergence 3).
            assertNotNull(routerSaw.get(), "the router must have been called");
            assertTrue(routerSaw.get().contains("\"branch\":\"left\""),
                    "the router must see the source output, got: " + routerSaw.get());
            // ...and the surviving branch's output reached end.
            assertEquals("{\"picked\":\"left\"}", endSaw.get(),
                    "end must see the left node's output");
        } finally {
            JniWorkflow.nativeRelease(handle);
        }
    }

    /** 建图：start → middle（条件路由 left/right）→ end，并记录各节点看到的输入。 */
    private static void buildGraph(long handle, AtomicReference<String> middleSaw,
            AtomicReference<String> endSaw, AtomicReference<String> routerSaw) {
        ok("setStartComp", JniWorkflow.nativeSetStartComp(handle, "start",
                inputs -> "{\"q\":7}", "{\"inputs_schema\":{},\"name\":\"Start\"}"));
        ok("addComponent(middle)", JniWorkflow.nativeAddComponent(handle, "middle",
                inputs -> {
                    middleSaw.set(inputs);
                    return "{\"branch\":\"left\",\"seen\":" + inputs + "}";
                },
                "{\"inputs_schema\":{\"q\":\"${start.q}\"}}"));
        ok("addComponent(left)", JniWorkflow.nativeAddComponent(handle, "left",
                inputs -> "{\"picked\":\"left\"}", "{}"));
        ok("addComponent(right)", JniWorkflow.nativeAddComponent(handle, "right",
                inputs -> "{\"picked\":\"right\"}", "{}"));
        ok("setEndComp", JniWorkflow.nativeSetEndComp(handle, "end",
                inputs -> {
                    endSaw.set(inputs);
                    return "{\"final\":" + inputs + "}";
                },
                "{\"inputs_schema\":{\"picked\":\"${left.picked}\"}}"));

        ok("addConnection(start->middle)",
                JniWorkflow.nativeAddConnection(handle, "\"start\"", "middle"));
        ok("addConditionalConnection", JniWorkflow.nativeAddConditionalConnection(
                handle, "middle", sourceOutput -> {
                    routerSaw.set(sourceOutput);
                    return sourceOutput.contains("left") ? "left" : "right";
                },
                "[\"left\",\"right\"]"));
        ok("addConnection(left->end)",
                JniWorkflow.nativeAddConnection(handle, "\"left\"", "end"));
        ok("addConnection(right->end)",
                JniWorkflow.nativeAddConnection(handle, "\"right\"", "end"));
    }


    @Test
    void a_streamed_run_yields_the_final_chunk() {
        long handle = JniWorkflow.nativeCreate("{\"id\":\"java-wf-stream\"}");
        try {
            ok("setStartComp", JniWorkflow.nativeSetStartComp(handle, "start",
                    inputs -> "{\"q\":1}", "{}"));
            ok("setEndComp", JniWorkflow.nativeSetEndComp(handle, "end",
                    inputs -> "{\"final\":true}",
                    "{\"inputs_schema\":{\"q\":\"${start.q}\"}}"));
            ok("addConnection(start->end)",
                    JniWorkflow.nativeAddConnection(handle, "\"start\"", "end"));

            String chunks = JniWorkflow.nativeStream(handle, "{}", "", "[\"output\"]");
            assertNotNull(chunks, "nativeStream must answer a JSON string");
            assertTrue(chunks.startsWith("["), "chunks must be a JSON array: " + chunks);
            assertTrue(chunks.contains("\"type\":\"workflow_final\""),
                    "the run must yield a final chunk, got: " + chunks);
            assertTrue(chunks.contains("\"final\":true"),
                    "the final chunk must carry the end output, got: " + chunks);
        } finally {
            JniWorkflow.nativeRelease(handle);
        }
    }

    @Test
    void a_router_may_select_several_targets() {
        long handle = JniWorkflow.nativeCreate("{\"id\":\"java-wf-fanout\"}");
        try {
            AtomicInteger leftRuns = new AtomicInteger();
            AtomicInteger rightRuns = new AtomicInteger();
            ok("setStartComp", JniWorkflow.nativeSetStartComp(handle, "start",
                    inputs -> "{}", "{}"));
            ok("addComponent(left)", JniWorkflow.nativeAddComponent(handle, "left",
                    inputs -> {
                        leftRuns.incrementAndGet();
                        return "{\"side\":\"left\"}";
                    }, "{}"));
            ok("addComponent(right)", JniWorkflow.nativeAddComponent(handle, "right",
                    inputs -> {
                        rightRuns.incrementAndGet();
                        return "{\"side\":\"right\"}";
                    }, "{}"));
            ok("setEndComp", JniWorkflow.nativeSetEndComp(handle, "end",
                    inputs -> "{\"done\":true}", "{}"));
            // The only edge out of start is the conditional one; the router
            // asks for both targets, as a JSON array.
            ok("addConditionalConnection", JniWorkflow.nativeAddConditionalConnection(
                    handle, "start", sourceOutput -> "[\"left\",\"right\"]",
                    "[\"left\",\"right\"]"));
            ok("addConnection(left->end)",
                    JniWorkflow.nativeAddConnection(handle, "\"left\"", "end"));
            ok("addConnection(right->end)",
                    JniWorkflow.nativeAddConnection(handle, "\"right\"", "end"));

            String result = JniWorkflow.nativeInvoke(handle, "{}", "");
            assertTrue(result.contains("\"state\":\"COMPLETED\""),
                    "run must complete, got: " + result);
            assertEquals(1, leftRuns.get(), "left must have run once");
            assertEquals(1, rightRuns.get(), "right must have run once");
        } finally {
            JniWorkflow.nativeRelease(handle);
        }
    }

    @Test
    void a_released_handle_answers_an_error_object() {
        long handle = JniWorkflow.nativeCreate("{\"id\":\"java-wf-released\"}");
        assertTrue(handle > 0, "nativeCreate must answer a handle");
        JniWorkflow.nativeRelease(handle);

        String result = JniWorkflow.nativeInvoke(handle, "{}", "");
        assertNotNull(result, "an unknown handle must answer an error object, not throw");
        assertTrue(result.contains("182201"),
                "the error must carry the invalid-handle code, got: " + result);
        assertTrue(result.contains("unknown workflow handle"),
                "the error must name the handle, got: " + result);
        // Release is idempotent.
        JniWorkflow.nativeRelease(handle);
    }

    @Test
    void draw_answers_mermaid_source_or_the_empty_string() {
        long handle = JniWorkflow.nativeCreate("{\"id\":\"java-wf-draw\"}");
        try {
            ok("setStartComp", JniWorkflow.nativeSetStartComp(handle, "start",
                    inputs -> "{}", "{}"));
            ok("setEndComp", JniWorkflow.nativeSetEndComp(handle, "end",
                    inputs -> "{}", "{}"));
            ok("addConnection(start->end)",
                    JniWorkflow.nativeAddConnection(handle, "\"start\"", "end"));

            String drawn = JniWorkflow.nativeDraw(handle, "Draw", "false");
            assertNotNull(drawn, "nativeDraw must answer a string");
            // The shadow graph is built only when WORKFLOW_DRAWABLE was set at
            // construction time (divergence 8), so a closed gate answers the
            // empty string; both arms are legitimate here.
            if (!drawn.isEmpty()) {
                assertTrue(drawn.contains("flowchart TB"),
                        "an open gate must render Mermaid, got: " + drawn);
                assertTrue(drawn.contains("start") && drawn.contains("end"),
                        "the diagram must carry the registered nodes, got: " + drawn);
            }
        } finally {
            JniWorkflow.nativeRelease(handle);
        }
    }

    @Test
    void an_unreadable_card_is_rejected_with_a_zero_handle() {
        assertEquals(0, JniWorkflow.nativeCreate("not json"),
                "an unreadable card must answer 0");
        // A zero handle is unknown, like a released one.
        String result = JniWorkflow.nativeInvoke(0, "{}", "");
        assertTrue(result.contains("182201"), "a zero handle must be unknown: " + result);
    }

    @Test
    void a_bad_builder_argument_answers_an_error_object() {
        long handle = JniWorkflow.nativeCreate("{\"id\":\"java-wf-bad-arg\"}");
        try {
            // A JSON array whose second element is not a string is not a valid
            // edge source.
            String result = JniWorkflow.nativeAddConnection(handle, "[\"start\",3]", "end");
            assertFalse("ok".equals(result), "a bad source must not answer ok");
            assertTrue(result.contains("182202"),
                    "the error must carry the build code, got: " + result);
        } finally {
            JniWorkflow.nativeRelease(handle);
        }
    }
}
