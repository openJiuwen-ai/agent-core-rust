/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.duplexagent.ReActControllerAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Assumptions;

import java.lang.reflect.Field;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Phase 2d spike: drive the rust-native {@link ReActControllerAgent} (the
 * thin-shell base that {@code NaviAgent} delegates to) end-to-end against a
 * real model endpoint, to surface the true blocker for the duplex sink.
 *
 * <p>Tagged {@code @Tag("spike")} so it is EXCLUDED from the default
 * {@code mvn install} / {@code mvn test} (surefire {@code excludedGroups=spike}).
 * Run explicitly:
 * <pre>mvn test -Dtest=NaviAgentRustSpikeTest -Dgroups=spike</pre>
 *
 * <p>What this records (printed to stdout, asserted only for construction):
 * <ol>
 *   <li>rust handle built at construction ({@code jniAgent} non-null via reflection)</li>
 *   <li>{@code registerRail} delivers callbacks back through the JNI rail bridge</li>
 *   <li>{@code getAbilityManager().add(ToolCard)} — does the rust side see the tool?</li>
 *   <li>{@code invoke()} with a normal query and a tool-call-inducing query</li>
 * </ol>
 *
 * <p>Failures here are SPIKE DATA, not test regressions — the goal is to locate
 * the real impedance (expected: the duplex {@code tool_instances} bridge gap,
 * since {@code DuplexAbilityManager::dispatch_with_kwargs} queries
 * {@code Runner::global()} not the per-agent {@code tool_instances}). Each step
 * prints + swallows its own exception so the run continues and records where it
 * actually breaks.
 */
@Tag("spike")
class NaviAgentRustSpikeTest {

    // Real model endpoint config for the spike. The API key is read from the
    // DEEPSEEK_API_KEY environment variable ONLY — it must never be hardcoded
    // in source (committing a real secret is blocked). The other fields have
    // safe public defaults (a base URL / model name are not secrets), but can
    // be overridden via env vars for a different provider. If the key is absent,
    // the test is skipped (JUnit Assumptions) rather than failing.
    private static final String PROVIDER = System.getenv().getOrDefault("DEEPSEEK_PROVIDER", "OpenAI");
    private static final String API_KEY = System.getenv("DEEPSEEK_API_KEY");
    private static final String API_BASE = System.getenv().getOrDefault("DEEPSEEK_API_BASE", "https://api.deepseek.com");
    private static final String MODEL_NAME = System.getenv().getOrDefault("DEEPSEEK_MODEL", "deepseek-v4-flash");

    @Test
    void spike_fullPath() {
        // Skip (not fail) when no real API key is in the env — the spike hits a
        // live model endpoint, so it can't run in CI / without credentials.
        Assumptions.assumeTrue(API_KEY != null && !API_KEY.isBlank(),
                "DEEPSEEK_API_KEY env var must be set to run the spike (real model endpoint)");

        // ── Step 1: build the rust-backed agent (mirrors NaviAgent ctor) ────
        ReActAgentConfig rc = new ReActAgentConfig();
        rc.configureModelClient(PROVIDER, API_KEY, API_BASE, MODEL_NAME, false);
        ReactRuntimeConfig runtimeConfig = new ReactRuntimeConfig(rc, "You are a helpful assistant.");

        AgentCard card = new AgentCard();
        card.setName("navi_spike");
        card.setDescription("NaviAgent rust-spike stand-in");

        ReActControllerAgent agent = new ReActControllerAgent(card, runtimeConfig, null);
        System.out.println("[spike] step1 agent constructed: " + agent.getClass().getName());

        // Reflect jniAgent to confirm the rust handle is live (construction
        // success is the only hard assertion — everything after is recorded data).
        Object jniAgent = reflectField(agent, "jniAgent");
        System.out.println("[spike] step1 jniAgent (reflected) = " + jniAgent);
        assertNotNull(jniAgent, "rust handle must be built at construction (2a thin shell)");

        // DIAG: serialize reactConfig the same way buildRustAgent does
        // (SNAKE_CASE) and print the model_client_config subtree, to see why
        // rust ReactLoop init reports "model_client_config is required".
        diagSerializeReactConfig(rc);

        // ── Step 2: register a recording rail ───────────────────────────────
        RecordingRail rail = new RecordingRail();
        try {
            agent.registerRail(rail);
            System.out.println("[spike] step2 registerRail OK");
        } catch (Throwable t) {
            System.out.println("[spike] step2 registerRail FAILED: " + t);
            throw t;
        }

        // ── Step 3: register a tool card via the ability manager ─────────────
        com.openjiuwen.core.foundation.tool.ToolCard toolCard = buildEchoToolCard();
        AbilityManager am = agent.getAbilityManager();
        System.out.println("[spike] step3 abilityManager class = " + am.getClass().getName());
        try {
            boolean added = am.add(toolCard).added();
            System.out.println("[spike] step3 add(toolCard).added = " + added);
        } catch (Throwable t) {
            System.out.println("[spike] step3 add(toolCard) FAILED: " + t);
        }

        // ── Step 3b (2c-β-6): register an EXECUTABLE echo tool instance. ─────
        // Runner.resourceMgr().addTool sinks the instance to rust
        // Runner::global() via the new dispatch bridge, so the rust loop's
        // get_tool_from_resource_mgr resolves it and really invokes the java
        // func (was: "Ability not found in resource_mgr: echo_tool"). The tag
        // is the agent card id — the rust loop queries with the same tag.
        try {
            LocalFunction echoTool = new LocalFunction(toolCard, inputs -> {
                ECHO_INVOCATION.set("inputs=" + inputs);
                return Map.of("output", "echo: " + inputs.get("text"));
            });
            com.openjiuwen.core.runner.Runner.resourceMgr().addTool(echoTool, agent.getCard().getId());
            System.out.println("[spike] step3b resourceMgr.addTool(echoTool, agentId) OK");
        } catch (Throwable t) {
            System.out.println("[spike] step3b resourceMgr.addTool FAILED: " + t);
        }

        // ── Step 4: invoke with a normal query (no tool needed) ────────────
        // invoke() throws if session==null, so pass a minimal stub Session
        // (only the 3 abstract methods); the rust path only uses
        // getSessionId() as a conversation_id fallback.
        Session session = stubSession("spike-session");
        Map<String, Object> inputs = new LinkedHashMap<>();
        inputs.put("query", "Say hello in one short sentence.");
        inputs.put("conversation_id", "spike-conv-1");
        invokeAndRecord(agent, inputs, session, "step4-normal-query");

        // ── Step 5: invoke with a tool-call-inducing query ──────────────────
        Map<String, Object> inputs2 = new LinkedHashMap<>();
        inputs2.put("query", "Use the echo_tool to echo back the word 'hello'.");
        inputs2.put("conversation_id", "spike-conv-2");
        invokeAndRecord(agent, inputs2, session, "step5-tool-call-query");

        // ── Step 6: record which rails fired ────────────────────────────────
        System.out.println("[spike] step6 rail beforeInvoke fired = " + rail.beforeInvoke.get());
        System.out.println("[spike] step6 rail beforeModelCall fired = " + rail.beforeModelCall.get()
                + " count=" + rail.beforeModelCount.get());
        System.out.println("[spike] step6 rail onModelException fired = " + rail.onModelException.get()
                + " msg=" + rail.modelExceptionRef.get());
        System.out.println("[spike] step6 rail beforeToolCall fired = " + rail.beforeToolCall.get());
        System.out.println("[spike] step6 rail afterToolCall fired = " + rail.afterToolCall.get());
        // 2c-β-6 proof: the java echo func really executed (called back from
        // the rust loop through JniCallbackTool), not an ability-not-found.
        System.out.println("[spike] step6 echo tool invoked = " + (ECHO_INVOCATION.get() != null)
                + " " + ECHO_INVOCATION.get());

        assertTrue(rail.beforeInvoke.get(),
                "beforeInvoke rail must fire (proves the 2b JNI rail bridge delivers callbacks)");
        assertTrue(ECHO_INVOCATION.get() != null && ECHO_INVOCATION.get().contains("hello"),
                "2c-β-6: the java echo tool must really execute via the dispatch bridge "
                        + "(rust get_tool_from_resource_mgr -> JniCallbackTool -> LocalFunction)");

        // ── Step 7: stream path (duplex_native_stream collect-all bridge) ───
        // Same two queries through agent.stream: chunks must flow and the java
        // echo tool must execute on the stream path too (ECHO reset first).
        try {
            Map<String, Object> sInputs = new LinkedHashMap<>();
            sInputs.put("query", "Say hi in one short sentence.");
            sInputs.put("conversation_id", "spike-conv-3");
            int normalChunks = 0;
            Object lastChunk = null;
            java.util.Iterator<Object> it = agent.stream(sInputs, session, java.util.List.of());
            while (it.hasNext()) {
                lastChunk = it.next();
                normalChunks++;
            }
            String preview = String.valueOf(lastChunk);
            System.out.println("[spike] step7a stream-normal chunks=" + normalChunks
                    + " last=" + preview.substring(0, Math.min(160, preview.length())));

            ECHO_INVOCATION.set(null);
            Map<String, Object> sInputs2 = new LinkedHashMap<>();
            sInputs2.put("query", "Use the echo_tool to echo back the word 'hello'.");
            sInputs2.put("conversation_id", "spike-conv-4");
            int toolChunks = 0;
            java.util.Iterator<Object> it2 = agent.stream(sInputs2, session, java.util.List.of());
            while (it2.hasNext()) {
                it2.next();
                toolChunks++;
            }
            System.out.println("[spike] step7b stream-tool-call chunks=" + toolChunks
                    + " echo invoked = " + (ECHO_INVOCATION.get() != null) + " " + ECHO_INVOCATION.get());
            assertTrue(normalChunks > 0 && toolChunks > 0,
                    "stream path must yield chunks for both queries");
            assertTrue(ECHO_INVOCATION.get() != null && ECHO_INVOCATION.get().contains("hello"),
                    "stream path: the java echo tool must really execute (dispatch bridge)");
        } catch (Throwable t) {
            System.out.println("[spike] step7 stream FAILED: " + t);
            throw t;
        }
    }

    /** Records the java echo func's invocation (2c-β-6 dispatch-bridge proof). */
    private static final AtomicReference<String> ECHO_INVOCATION = new AtomicReference<>();

    private void invokeAndRecord(ReActControllerAgent agent, Map<String, Object> inputs,
                                 Session session, String label) {
        try {
            Object result = agent.invoke(inputs, session);
            System.out.println("[spike] " + label + " result = " + result);
        } catch (Throwable t) {
            System.out.println("[spike] " + label + " threw: " + t);
            Throwable c = t.getCause();
            if (c != null) {
                System.out.println("[spike] " + label + " cause: " + c);
            }
        }
    }

    private static Session stubSession(String id) {
        return new Session() {
            @Override
            public String getSessionId() {
                return id;
            }

            @Override
            public Object getState(String key) {
                return null;
            }

            @Override
            public void updateState(Map<String, Object> state) {
            }
        };
    }

    private static com.openjiuwen.core.foundation.tool.ToolCard buildEchoToolCard() {
        // Minimal ToolCard describing an echo tool. The spike records whether
        // the rust duplex side can resolve + invoke it (expected gap: it cannot,
        // because duplex dispatch queries Runner::global() not tool_instances).
        com.openjiuwen.core.foundation.tool.ToolCard tc = new com.openjiuwen.core.foundation.tool.ToolCard();
        tc.setName("echo_tool");
        tc.setDescription("Echoes the provided text back.");
        Map<String, Object> schema = new LinkedHashMap<>();
        Map<String, Object> props = new LinkedHashMap<>();
        Map<String, Object> textProp = new LinkedHashMap<>();
        textProp.put("type", "string");
        textProp.put("description", "The text to echo.");
        props.put("text", textProp);
        schema.put("type", "object");
        schema.put("properties", props);
        schema.put("required", List.of("text"));
        tc.setInputParams(schema);
        return tc;
    }

    private static void diagSerializeReactConfig(ReActAgentConfig rc) {
        try {
            com.fasterxml.jackson.databind.json.JsonMapper snake =
                    com.fasterxml.jackson.databind.json.JsonMapper.builder()
                            .propertyNamingStrategy(
                                    com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE)
                            .build();
            String json = snake.writeValueAsString(rc);
            System.out.println("[spike-diag] reactConfig snake_case json = " + json);
            // Extract model_client_config subtree for a focused view.
            com.fasterxml.jackson.databind.JsonNode tree = snake.readTree(json);
            System.out.println("[spike-diag] model_client_config node = "
                    + tree.get("model_client_config"));
            System.out.println("[spike-diag] model_config_obj node = "
                    + tree.get("model_config_obj"));
        } catch (Throwable t) {
            System.out.println("[spike-diag] serialize failed: " + t);
        }
    }

    private static Object reflectField(Object target, String name) {
        try {
            Field f = target.getClass().getDeclaredField(name);
            f.setAccessible(true);
            return f.get(target);
        } catch (NoSuchFieldException e) {
            System.out.println("[spike] reflect " + name + " no such field on "
                    + target.getClass().getName());
            return null;
        } catch (Throwable t) {
            System.out.println("[spike] reflect " + name + " failed: " + t);
            return null;
        }
    }

    /** Records which lifecycle callbacks fire; no behavior. */
    static final class RecordingRail extends AgentRail {
        final AtomicBoolean beforeInvoke = new AtomicBoolean();
        final AtomicBoolean beforeModelCall = new AtomicBoolean();
        final AtomicInteger beforeModelCount = new AtomicInteger();
        final AtomicBoolean onModelException = new AtomicBoolean();
        final AtomicReference<String> modelExceptionRef = new AtomicReference<>();
        final AtomicBoolean beforeToolCall = new AtomicBoolean();
        final AtomicBoolean afterToolCall = new AtomicBoolean();

        @Override
        public void beforeInvoke(AgentCallbackContext ctx) {
            beforeInvoke.set(true);
        }

        @Override
        public void beforeModelCall(AgentCallbackContext ctx) {
            beforeModelCall.set(true);
            beforeModelCount.incrementAndGet();
        }

        @Override
        public void onModelException(AgentCallbackContext ctx) {
            onModelException.set(true);
            modelExceptionRef.set(ctx != null ? String.valueOf(ctx.getException()) : null);
        }

        @Override
        public void beforeToolCall(AgentCallbackContext ctx) {
            beforeToolCall.set(true);
        }

        @Override
        public void afterToolCall(AgentCallbackContext ctx) {
            afterToolCall.set(true);
        }
    }
}
