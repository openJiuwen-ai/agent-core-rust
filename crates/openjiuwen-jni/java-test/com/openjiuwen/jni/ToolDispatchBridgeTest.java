/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;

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
}
