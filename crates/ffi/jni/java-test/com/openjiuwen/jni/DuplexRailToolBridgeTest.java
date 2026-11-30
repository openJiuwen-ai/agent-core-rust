/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Duplex rail-carried tool bridge regression.
 *
 * <p>The duplex agent keeps tool <b>instances</b> in the process-global
 * {@code Runner.resourceMgr()} (execution resolves them from
 * {@code Runner::global()}), so a rail only needs its {@link ToolCard}
 * advertised to the Rust agent. {@code DuplexAbilityManager.add(ToolCard)}
 * already double-writes the card into the duplex shared inbox; this test
 * guards that {@code registerRail} actually calls it and that
 * {@code unregisterRail} removes the card again (native {@code removeTool}).</p>
 *
 * <p>CI-safe and default-run: a loopback HTTP server plays the model and the
 * test inspects the {@code tools} array the Rust loop actually sent.</p>
 */
class DuplexRailToolBridgeTest {

    @Test
    void duplexRegisterRailBridgesCarriedToolCardsAndUnregisterRemovesThem() throws Exception {
        AtomicInteger modelCalls = new AtomicInteger();
        List<String> requestBodies = new ArrayList<>();
        HttpServer server = SingleAgentRailBridgeTest.startMockModel(
                modelCalls, null, requestBodies::add);
        DuplexReActAgent agent = null;
        try {
            int port = server.getAddress().getPort();
            ReActAgentConfig rc = new ReActAgentConfig();
            rc.configureModelClient("OpenAI", "ci-test-key",
                    "http://127.0.0.1:" + port, "mock-model", false);
            ReactRuntimeConfig runtimeConfig =
                    new ReactRuntimeConfig(rc, "You are a helpful assistant.");

            AgentCard card = new AgentCard();
            card.setName("duplex_rail_tool_ci");
            card.setDescription("duplex rail tool bridge regression");

            agent = new DuplexReActAgent(card, runtimeConfig, null);

            ToolCard railTool = new ToolCard();
            railTool.setName("duplex_rail_echo");
            railTool.setDescription("tool carried by a duplex rail");

            AgentRail rail = new AgentRail(List.of(railTool)) {
                @Override
                public void beforeInvoke(AgentCallbackContext ctx) {
                }
            };
            agent.registerRail(rail);

            agent.invoke(SingleAgentRailBridgeTest.inputs("first", "duplex-rail-tool-1"),
                    stubSession("duplex-rail-tool-1"));
            assertTrue(requestBodies.stream().anyMatch(b -> b.contains("\"name\":\"duplex_rail_echo\"")),
                    "the duplex rail-carried tool must be visible to the model; requests="
                            + requestBodies);
            assertEquals(1, modelCalls.get(), "one model round expected for a plain answer");

            int before = requestBodies.size();
            agent.unregisterRail(rail);
            agent.invoke(SingleAgentRailBridgeTest.inputs("second", "duplex-rail-tool-2"),
                    stubSession("duplex-rail-tool-2"));
            assertTrue(requestBodies.size() > before, "second invoke must reach the model");
            List<String> secondRun = requestBodies.subList(before, requestBodies.size());
            assertFalse(secondRun.stream().anyMatch(b -> b.contains("\"name\":\"duplex_rail_echo\"")),
                    "after unregister the duplex rail tool must no longer be advertised; requests="
                            + secondRun);
        } finally {
            destroyQuietly(agent);
            server.stop(0);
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

    /** The duplex agent has no public destroy(); reach the JNI handle directly. */
    private static void destroyQuietly(DuplexReActAgent agent) {
        if (agent == null) {
            return;
        }
        try {
            Field f = agent.getClass().getDeclaredField("jniAgent");
            f.setAccessible(true);
            Object jni = f.get(agent);
            if (jni instanceof JniDuplexReActAgent handle) {
                handle.destroy();
            }
        } catch (ReflectiveOperationException | RuntimeException ignored) {
            // best-effort cleanup only
        }
    }
}
