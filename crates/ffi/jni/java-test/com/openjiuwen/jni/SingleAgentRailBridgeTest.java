/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.google.gson.Gson;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.NativeRailBinding;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.Test;

import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * Single-agent {@code registerRail(AgentRail)} bridge regression.
 *
 * <p>Guards the bug where the Rust-backed {@code ReActAgent} inherited the
 * Java-only {@code BaseAgent.registerRail}: rails were stored on the Java side
 * but never bridged to the Rust loop, so no hook ever fired. {@code
 * registerCallback(...)} worked because it already had a native bridge; the
 * duplex agent worked because it overrode {@code registerRail}.</p>
 *
 * <p>CI-safe and default-run (no {@code @Tag("spike")}, no real model): a
 * loopback {@link HttpServer} plays an OpenAI-compatible endpoint. The first
 * response asks for a tool call, the second answers in plain text, which makes
 * the Rust loop traverse the full invoke → model → tool → model → finish path.</p>
 */
class SingleAgentRailBridgeTest {

    private static final Gson GSON = new Gson();

    // ── fake OpenAI endpoint ────────────────────────────────────────────────

    /**
     * @param toolToCall name the first response asks the loop to call, or
     *                   {@code null} to answer in plain text immediately
     * @param requestSink receives each request body (used to assert what tool
     *                    list the Rust loop sent to the model)
     */
    static HttpServer startMockModel(AtomicInteger calls, String toolToCall,
                                             java.util.function.Consumer<String> requestSink) throws Exception {
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/chat/completions", exchange -> {
            String requestBody = new String(exchange.getRequestBody().readAllBytes(),
                    StandardCharsets.UTF_8);
            if (requestSink != null) {
                requestSink.accept(requestBody);
            }
            int n = calls.incrementAndGet();
            String response = (n == 1 && toolToCall != null)
                    ? toolCallResponse(toolToCall) : finalResponse();
            byte[] body = response.getBytes(StandardCharsets.UTF_8);
            exchange.getResponseHeaders().add("Content-Type", "application/json");
            exchange.sendResponseHeaders(200, body.length);
            try (OutputStream os = exchange.getResponseBody()) {
                os.write(body);
            }
        });
        server.start();
        return server;
    }

    private static HttpServer startMockModel(AtomicInteger calls) throws Exception {
        return startMockModel(calls, "echo_tool", null);
    }

    /** First turn: ask the loop to call {@code toolName}. */
    private static String toolCallResponse(String toolName) {
        Map<String, Object> function = new LinkedHashMap<>();
        function.put("name", toolName);
        function.put("arguments", "{\"text\":\"hi\"}");
        Map<String, Object> toolCall = new LinkedHashMap<>();
        toolCall.put("id", "call_1");
        toolCall.put("type", "function");
        toolCall.put("index", 0);
        toolCall.put("function", function);
        Map<String, Object> message = new LinkedHashMap<>();
        message.put("role", "assistant");
        message.put("content", null);
        message.put("tool_calls", List.of(toolCall));
        Map<String, Object> choice = new LinkedHashMap<>();
        choice.put("index", 0);
        choice.put("message", message);
        choice.put("finish_reason", "tool_calls");
        return GSON.toJson(envelope(List.of(choice)));
    }

    /** Second turn: plain answer, loop terminates. */
    static String finalResponse() {
        Map<String, Object> message = new LinkedHashMap<>();
        message.put("role", "assistant");
        message.put("content", "done");
        Map<String, Object> choice = new LinkedHashMap<>();
        choice.put("index", 0);
        choice.put("message", message);
        choice.put("finish_reason", "stop");
        return GSON.toJson(envelope(List.of(choice)));
    }

    private static Map<String, Object> envelope(List<Map<String, Object>> choices) {
        Map<String, Object> resp = new LinkedHashMap<>();
        resp.put("id", "chatcmpl-test");
        resp.put("object", "chat.completion");
        resp.put("created", 0);
        resp.put("model", "mock-model");
        resp.put("choices", choices);
        resp.put("usage", Map.of("prompt_tokens", 1, "completion_tokens", 1, "total_tokens", 2));
        return resp;
    }

    // ── fixtures ────────────────────────────────────────────────────────────

    private static Tool echoTool() {
        ToolCard card = new ToolCard();
        card.setName("echo_tool");
        card.setDescription("echo tool used by the rail bridge regression");
        Map<String, Object> schema = new LinkedHashMap<>();
        Map<String, Object> props = new LinkedHashMap<>();
        props.put("text", Map.of("type", "string"));
        schema.put("type", "object");
        schema.put("properties", props);
        schema.put("required", List.of("text"));
        card.setInputParams(schema);
        return new LocalFunction(card, inputs -> Map.of("output", "echo: " + inputs.get("text")));
    }

    /** Counts every hook; an un-overridden hook is not registered at all. */
    private static final class RecordingRail extends AgentRail {
        private final Map<AgentCallbackEvent, AtomicInteger> counts =
                new EnumMap<>(AgentCallbackEvent.class);
        private final List<String> order = new ArrayList<>();

        RecordingRail() {
            for (AgentCallbackEvent e : AgentCallbackEvent.values()) {
                counts.put(e, new AtomicInteger());
            }
        }

        private void hit(AgentCallbackEvent e) {
            counts.get(e).incrementAndGet();
            synchronized (order) {
                order.add(e.name());
            }
        }

        int count(AgentCallbackEvent e) {
            return counts.get(e).get();
        }

        List<String> order() {
            synchronized (order) {
                return new ArrayList<>(order);
            }
        }

        @Override
        public void beforeInvoke(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.BEFORE_INVOKE);
        }

        @Override
        public void afterInvoke(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.AFTER_INVOKE);
        }

        @Override
        public void beforeModelCall(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.BEFORE_MODEL_CALL);
        }

        @Override
        public void afterModelCall(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.AFTER_MODEL_CALL);
        }

        @Override
        public void onModelException(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.ON_MODEL_EXCEPTION);
        }

        @Override
        public void beforeToolCall(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.BEFORE_TOOL_CALL);
        }

        @Override
        public void afterToolCall(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.AFTER_TOOL_CALL);
        }

        @Override
        public void onToolException(AgentCallbackContext ctx) {
            hit(AgentCallbackEvent.ON_TOOL_EXCEPTION);
        }
    }

    @SuppressWarnings("unchecked")
    static Map<String, Object> inputs(String query, String conversationId) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("query", query);
        m.put("conversation_id", conversationId);
        return m;
    }

    // ── tests ───────────────────────────────────────────────────────────────

    /**
     * P0: a rail registered via {@code registerRail} must fire on the Rust loop.
     * P1: after {@code unregisterRail} it must stop firing.
     */
    @Test
    void registerRailBridgesHooksToRustLoopAndUnregisterStopsThem() throws Exception {
        AtomicInteger modelCalls = new AtomicInteger();
        HttpServer server = startMockModel(modelCalls);
        ReActAgent agent = null;
        try {
            int port = server.getAddress().getPort();
            ReActAgentConfig rc = new ReActAgentConfig();
            rc.configureModelClient("OpenAI", "ci-test-key",
                    "http://127.0.0.1:" + port, "mock-model", false);

            AgentCard card = new AgentCard();
            card.setName("rail_bridge_ci");
            card.setDescription("single-agent rail bridge regression");

            agent = new ReActAgent(card);
            agent.configure(rc);
            agent.registerTool(echoTool());

            RecordingRail rail = new RecordingRail();
            agent.registerRail(rail);

            agent.invoke(inputs("say hi", "rail-bridge-conv-1"), null);
            agent.waitForRails();

            assertRailEventsFired(rail, modelCalls);

            assertUnregisterStopsRails(agent, rail);
        } finally {
            if (agent != null) {
                agent.destroy();
            }
            server.stop(0);
        }
    }

    /** 模型/工具/invoke 事件都应经 JNI 桥回到 Java rail，且 before/after 成对。 */
    private static void assertRailEventsFired(RecordingRail rail, AtomicInteger modelCalls) {
        assertTrue(rail.count(AgentCallbackEvent.BEFORE_INVOKE) >= 1,
                "beforeInvoke must fire through the Rust loop; order=" + rail.order());
        assertTrue(rail.count(AgentCallbackEvent.BEFORE_MODEL_CALL) >= 2,
                "beforeModelCall must fire for both model turns; order=" + rail.order());
        assertTrue(rail.count(AgentCallbackEvent.BEFORE_TOOL_CALL) >= 1,
                "beforeToolCall must fire for the tool call; order=" + rail.order());
        assertEquals(rail.count(AgentCallbackEvent.BEFORE_MODEL_CALL),
                rail.count(AgentCallbackEvent.AFTER_MODEL_CALL),
                "before/after model counts must pair (no double-fire); order=" + rail.order());
        assertEquals(rail.count(AgentCallbackEvent.BEFORE_TOOL_CALL),
                rail.count(AgentCallbackEvent.AFTER_TOOL_CALL),
                "before/after tool counts must pair (no double-fire); order=" + rail.order());
        assertEquals(0, rail.count(AgentCallbackEvent.ON_MODEL_EXCEPTION), "no model exception expected");
        assertEquals(0, rail.count(AgentCallbackEvent.ON_TOOL_EXCEPTION), "no tool exception expected");
        assertTrue(modelCalls.get() >= 2, "the loop must make the tool round + final round");
    }

    /** P1：unregisterRail 之后再 invoke，Rust 侧 rail 不得再触发任何事件。 */
    private static void assertUnregisterStopsRails(ReActAgent agent, RecordingRail rail) throws Exception {
        agent.unregisterRail(rail);
        int modelBefore = rail.count(AgentCallbackEvent.BEFORE_MODEL_CALL);
        int toolBefore = rail.count(AgentCallbackEvent.BEFORE_TOOL_CALL);
        int invokeBefore = rail.count(AgentCallbackEvent.BEFORE_INVOKE);

        agent.invoke(inputs("again", "rail-bridge-conv-2"), null);
        agent.waitForRails();

        assertEquals(modelBefore, rail.count(AgentCallbackEvent.BEFORE_MODEL_CALL),
                "after unregisterRail the bridged rail must not fire (model)");
        assertEquals(toolBefore, rail.count(AgentCallbackEvent.BEFORE_TOOL_CALL),
                "after unregisterRail the bridged rail must not fire (tool)");
        assertEquals(invokeBefore, rail.count(AgentCallbackEvent.BEFORE_INVOKE),
                "after unregisterRail the bridged rail must not fire (invoke)");
    }


    /**
     * Rail-carried tools: {@code rail.getTools()} cards must reach the Rust
     * ability manager (visible in the request's {@code tools} array) and must
     * disappear again on {@code unregisterRail}.
     *
     * <p>The card carries no executable instance here, so this exercises the
     * metadata bridge specifically. Executable rail tools are already covered
     * by {@code registerToolsWithJni()}, which pushes every instance found in
     * {@code Runner.resourceMgr()} to the Rust agent before each invoke.</p>
     */
    @Test
    void registerRailBridgesCarriedToolCardsAndUnregisterRemovesThem() throws Exception {
        AtomicInteger modelCalls = new AtomicInteger();
        List<String> requestBodies = new ArrayList<>();
        HttpServer server = startMockModel(modelCalls, null, requestBodies::add);
        ReActAgent agent = null;
        try {
            int port = server.getAddress().getPort();
            ReActAgentConfig rc = new ReActAgentConfig();
            rc.configureModelClient("OpenAI", "ci-test-key",
                    "http://127.0.0.1:" + port, "mock-model", false);

            AgentCard card = new AgentCard();
            card.setName("rail_tool_ci");

            agent = new ReActAgent(card);
            agent.configure(rc);

            ToolCard railTool = new ToolCard();
            railTool.setName("rail_echo");
            railTool.setDescription("tool carried by a rail");

            AgentRail rail = new AgentRail(List.of(railTool)) {
                @Override
                public void beforeInvoke(AgentCallbackContext ctx) {
                }
            };
            agent.registerRail(rail);

            agent.invoke(inputs("first", "rail-tool-conv-1"), null);
            assertEquals(1, requestBodies.size(), "one model round expected");
            assertTrue(requestBodies.get(0).contains("\"name\":\"rail_echo\""),
                    "the rail-carried tool must be visible to the model (rust ability manager);"
                            + " request=" + requestBodies.get(0));

            // Java-side parity with the pure-Java kernel.
            assertNotNull(agent.getAbilityManager().get("rail_echo"),
                    "rail tool must also be in the Java ability manager");

            agent.unregisterRail(rail);
            assertNull(agent.getAbilityManager().get("rail_echo"),
                    "unregisterRail must drop the rail tool from the Java ability manager");

            agent.invoke(inputs("second", "rail-tool-conv-2"), null);
            assertEquals(2, requestBodies.size());
            assertFalse(requestBodies.get(1).contains("\"name\":\"rail_echo\""),
                    "after unregister the rail tool must no longer be advertised;"
                            + " request=" + requestBodies.get(1));
        } finally {
            if (agent != null) {
                agent.destroy();
            }
            server.stop(0);
        }
    }

    /** A rail that overrides nothing must register cleanly (bridge is a no-op). */
    @Test
    void registerRailWithNoOverriddenHooksDoesNotThrow() throws Exception {
        ReActAgent agent = null;
        try {
            AgentCard card = new AgentCard();
            card.setName("rail_bridge_empty");
            agent = new ReActAgent(card);
            agent.registerRail(new AgentRail() { });
            agent.unregisterRail(new AgentRail() { });
        } finally {
            if (agent != null) {
                agent.destroy();
            }
        }
    }

    @Test
    void repeated_registration_is_identity_idempotent_and_destroy_uninitializes_plain_rails() {
        AtomicInteger initCalls = new AtomicInteger();
        AtomicInteger uninitCalls = new AtomicInteger();
        AgentCard card = new AgentCard();
        card.setName("rail_lifecycle_identity");
        ReActAgent agent = new ReActAgent(card);
        AgentRail rail = new AgentRail() {
            @Override
            public void init(Object owner) {
                initCalls.incrementAndGet();
            }

            @Override
            public void uninit(Object owner) {
                uninitCalls.incrementAndGet();
            }
        };

        agent.registerRail(rail);
        agent.registerRail(rail);
        assertEquals(1, initCalls.get(), "one rail instance must initialize once");

        agent.destroy();
        assertEquals(1, uninitCalls.get(), "destroy must uninitialize plain rails without hooks");
    }

    @Test
    void failed_native_attach_is_compensated_and_uninitialized() {
        AtomicInteger attachCalls = new AtomicInteger();
        AtomicInteger detachCalls = new AtomicInteger();
        AtomicInteger uninitCalls = new AtomicInteger();
        AgentCard card = new AgentCard();
        card.setName("rail_lifecycle_attach_rollback");
        ReActAgent agent = new ReActAgent(card);
        class BindingRail extends AgentRail implements NativeRailBinding {
            @Override
            public void uninit(Object owner) {
                uninitCalls.incrementAndGet();
            }

            @Override
            public void attach(String agentId) {
                attachCalls.incrementAndGet();
                throw new IllegalStateException("attach failed after partial native setup");
            }

            @Override
            public void detach(String agentId) {
                detachCalls.incrementAndGet();
            }
        }
        AgentRail rail = new BindingRail();

        try {
            assertThrows(IllegalStateException.class, () -> agent.registerRail(rail));
            assertEquals(1, attachCalls.get());
            assertEquals(1, detachCalls.get(), "failed attach must trigger compensating detach");
            assertEquals(1, uninitCalls.get(), "failed registration must still uninitialize the rail");
        } finally {
            agent.destroy();
        }
    }
}
