/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.duplexagent.ReActControllerAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import org.junit.jupiter.api.Test;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 2c-β-6 tool dispatch bridge regression (CI-safe: no model endpoint, runs in
 * the default {@code mvn test}). Verifies the {@code JniRunner.nativeAddCallbackTool}
 * JNI entry and the {@code ResourceMgr.addTool} auto-sink: a Java tool instance
 * registered into {@code Runner.resourceMgr()} is forwarded to the Rust
 * {@code Runner::global()} registry as a {@code JniCallbackTool} without
 * breaking the Java-side add. End-to-end execution (rust loop calling the
 * java func) is covered by {@code NaviAgentRustSpikeTest} with a real model.
 */
class ToolDispatchBridgeTest {

    private static ToolCard bridgeToolCard(String name) {
        ToolCard tc = new ToolCard();
        tc.setName(name);
        tc.setDescription("dispatch-bridge test tool");
        Map<String, Object> schema = new LinkedHashMap<>();
        Map<String, Object> props = new LinkedHashMap<>();
        props.put("text", Map.of("type", "string"));
        schema.put("type", "object");
        schema.put("properties", props);
        schema.put("required", List.of("text"));
        tc.setInputParams(schema);
        return tc;
    }

    @Test
    void nativeAddCallbackTool_registers_and_returns_added() {
        ToolCard card = bridgeToolCard("bridge_direct_tool");
        String cardJson = "{\"id\":\"" + card.getId() + "\",\"name\":\"bridge_direct_tool\","
                + "\"description\":\"dispatch-bridge test tool\",\"input_params\":{}}";
        JniToolCallback callback = inputsJson -> "{\"output\":\"ok\"}";
        String result = JniRunner.nativeAddCallbackTool(callback, cardJson, "bridge-test-tag");
        assertNotNull(result, "nativeAddCallbackTool must return a result string");
        assertTrue(result.startsWith("added_callback_"),
                "expected added_callback_* ack, got: " + result);
    }

    @Test
    void resourceMgrAddTool_sinks_to_rust_without_breaking_java_add() {
        LocalFunction tool = new LocalFunction(bridgeToolCard("bridge_sink_tool"),
                inputs -> Map.of("output", "echo: " + inputs.get("text")));
        // The add must not throw even though it now also sinks to rust.
        assertDoesNotThrow(() ->
                com.openjiuwen.core.runner.Runner.resourceMgr().addTool(tool, "bridge-test-tag"));
        // Java-side registry still resolves the instance (sink must not
        // replace or shadow the local registration).
        assertNotNull(com.openjiuwen.core.runner.Runner.resourceMgr().getTool("bridge_sink_tool"),
                "java registry must still resolve the tool by name");
    }

    /**
     * 2c-β-8 MCP tool visibility bridge: {@code abilityManager.add(McpServerConfig)}
     * now also forwards the server's already-registered tool cards to the rust
     * side (mirroring {@code AbilityManager.appendMcpToolInfos}). With no such
     * server in resourceMgr the expansion resolves zero cards — the java-side
     * add must still succeed (swallow-and-warn contract) and store the config.
     * The real expansion (cards reaching the rust loop) is verified by the
     * demo e2e against the live mcp-tool-service.
     */
    @Test
    void abilityManagerAddMcpServerConfig_does_not_break_java_add() {
        ReActAgentConfig rc = new ReActAgentConfig();
        rc.configureModelClient("OpenAI", "ci-dummy-key", "http://127.0.0.1:1", "ci-dummy-model", false);
        ReactRuntimeConfig runtimeConfig = new ReactRuntimeConfig(rc, "ci");
        AgentCard card = new AgentCard();
        card.setName("mcp_bridge_ci");
        card.setDescription("ci");
        ReActControllerAgent agent = new ReActControllerAgent(card, runtimeConfig, null);

        McpServerConfig config = McpServerConfig.builder()
                .serverId("ci-mcp-server")
                .serverName("ci-mcp-server")
                .serverPath("http://127.0.0.1:1/mcp/none")
                .build();
        assertDoesNotThrow(() -> agent.getAbilityManager().add(config));
        assertNotNull(agent.getAbilityManager().get("ci-mcp-server"),
                "java ability manager must store the McpServerConfig");
    }

    /**
     * Phase-3 agent-ability bridge: {@code abilityManager.add(AgentCard)}
     * wraps the agent-branch invocation (getAgent + runAgent) as a
     * {@code LocalFunction} and registers it via
     * {@code Runner.resourceMgr().addTool} — which also sinks it to the Rust
     * {@code Runner::global()} through the 2c-β-6 dispatch bridge. Here we
     * verify the java-side registration and that invoking the wrapper
     * without a registered agent instance surfaces the agent-branch's own
     * miss error (no remote proxy registered in this CI JVM).
     */
    @Test
    void abilityManagerAddAgentCard_sinks_executable_wrapper_to_resource_mgr() {
        ReActAgentConfig rc = new ReActAgentConfig();
        rc.configureModelClient("OpenAI", "ci-dummy-key", "http://127.0.0.1:1", "ci-dummy-model", false);
        ReactRuntimeConfig runtimeConfig = new ReactRuntimeConfig(rc, "ci");
        AgentCard owner = new AgentCard();
        owner.setName("agent_ability_ci_owner");
        owner.setDescription("ci");
        ReActControllerAgent agent = new ReActControllerAgent(owner, runtimeConfig, null);

        AgentCard remote = new AgentCard();
        remote.setId("ci-remote-agent");
        remote.setName("ci-remote-agent");
        remote.setDescription("ci remote");
        assertDoesNotThrow(() -> agent.getAbilityManager().add(remote));

        com.openjiuwen.core.foundation.tool.Tool wrapper =
                com.openjiuwen.core.runner.Runner.resourceMgr().getTool("ci-remote-agent");
        assertNotNull(wrapper, "agent-ability wrapper must resolve by agent name");
        Exception e = org.junit.jupiter.api.Assertions.assertThrows(Exception.class,
                () -> wrapper.invoke(Map.of("query", "hi"), Map.of()));
        assertTrue(String.valueOf(e.getMessage()).contains("Agent instance not found in resource_mgr"),
                "expected the agent-branch miss error, got: " + e.getMessage());
    }
}
