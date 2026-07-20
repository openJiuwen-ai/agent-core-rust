/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import org.a2aproject.sdk.spec.AgentCapabilities;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.spec.AgentInterface;
import org.a2aproject.sdk.spec.AgentSkill;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Builds SDK {@link AgentCard} instances with shared openJiuwen defaults.
 */
public final class A2aSdkAgentCardFactory {

    private A2aSdkAgentCardFactory() {
    }

    public static AgentCapabilities defaultCapabilities() {
        return AgentCapabilities.builder()
                .streaming(true)
                .pushNotifications(false)
                .extendedAgentCard(false)
                .build();
    }

    public static AgentCard buildJsonRpcCard(
            String name,
            String description,
            String version,
            String jsonRpcUrl,
            List<String> inputModes,
            List<String> outputModes,
            List<AgentSkill> skills,
            AgentCapabilities capabilities) {
        List<String> resolvedInputModes = inputModes == null || inputModes.isEmpty()
                ? A2aConstants.DEFAULT_INPUT_MODES
                : inputModes;
        List<String> resolvedOutputModes = outputModes == null || outputModes.isEmpty()
                ? A2aConstants.DEFAULT_OUTPUT_MODES
                : outputModes;
        AgentCapabilities resolvedCapabilities = capabilities != null ? capabilities : defaultCapabilities();
        List<AgentSkill> resolvedSkills = skills == null ? List.of() : skills;
        String transport = A2aConstants.TRANSPORT_JSONRPC;
        return AgentCard.builder()
                .name(name)
                .description(description)
                .version(version)
                .url(jsonRpcUrl)
                .preferredTransport(transport)
                .supportedInterfaces(List.of(new AgentInterface(transport, jsonRpcUrl)))
                .capabilities(resolvedCapabilities)
                .defaultInputModes(resolvedInputModes)
                .defaultOutputModes(resolvedOutputModes)
                .skills(resolvedSkills)
                .build();
    }

    public static Map<String, Object> agentCardToMap(AgentCard card) {
        if (card == null) {
            throw new IllegalArgumentException("A2A agent card must not be null");
        }
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("name", card.name());
        result.put("description", card.description());
        result.put("version", card.version());
        result.put("url", card.url());
        result.put("preferred_transport", card.preferredTransport());
        result.put("default_input_modes", card.defaultInputModes());
        result.put("default_output_modes", card.defaultOutputModes());
        if (card.supportedInterfaces() != null && !card.supportedInterfaces().isEmpty()) {
            List<Map<String, Object>> interfaces = new ArrayList<>();
            for (AgentInterface agentInterface : card.supportedInterfaces()) {
                Map<String, Object> item = new LinkedHashMap<>();
                item.put("protocolBinding", agentInterface.protocolBinding());
                item.put("url", agentInterface.url());
                item.put("protocolVersion", agentInterface.protocolVersion());
                interfaces.add(item);
            }
            result.put("supported_interfaces", interfaces);
        }
        return result;
    }
}
