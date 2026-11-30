/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.extensions.a2a.spec.A2aSpecConverter;
import com.openjiuwen.jni.JniA2aServer;
import org.a2aproject.sdk.spec.AgentCapabilities;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.spec.AgentInterface;
import org.a2aproject.sdk.spec.AgentSkill;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Builds SDK {@link AgentCard} instances for openJiuwen A2A server.
 */
public final class A2aAgentCardBuilder {

    private String name;
    private String description;
    // Mirrors the gold `A2aConstants` defaults (same values as rust a2a_constants).
    private String version = "1.0.0";
    private List<String> defaultInputModes = List.of("text/plain", "application/json");
    private List<String> defaultOutputModes = List.of("text/plain", "application/json");
    private AgentCapabilities capabilities;
    private List<AgentSkill> skills = List.of();

    private A2aAgentCardBuilder() {
    }

    public static A2aAgentCardBuilder builder() {
        return new A2aAgentCardBuilder();
    }

    public A2aAgentCardBuilder name(String name) {
        this.name = name;
        return this;
    }

    public A2aAgentCardBuilder description(String description) {
        this.description = description;
        return this;
    }

    public A2aAgentCardBuilder version(String version) {
        this.version = version;
        return this;
    }

    public A2aAgentCardBuilder defaultInputModes(List<String> defaultInputModes) {
        this.defaultInputModes = defaultInputModes;
        return this;
    }

    public A2aAgentCardBuilder defaultOutputModes(List<String> defaultOutputModes) {
        this.defaultOutputModes = defaultOutputModes;
        return this;
    }

    public A2aAgentCardBuilder capabilities(AgentCapabilities capabilities) {
        this.capabilities = capabilities;
        return this;
    }

    /**
     * Stage A 4.4: accept the local spec {@code com.openjiuwen.extensions.a2a.spec.AgentCapabilities}
     * POJO (starter no longer imports the SDK spec), converting to the SDK record
     * the JSON-RPC handler still requires (removed in stage B).
     */
    public A2aAgentCardBuilder capabilities(com.openjiuwen.extensions.a2a.spec.AgentCapabilities localCapabilities) {
        this.capabilities = A2aSpecConverter.toSdkCapabilities(localCapabilities);
        return this;
    }

    public A2aAgentCardBuilder skills(List<AgentSkill> skills) {
        this.skills = skills == null ? List.of() : List.copyOf(skills);
        return this;
    }

    /**
     * Stage A 4.4: accept local spec {@code com.openjiuwen.extensions.a2a.spec.AgentSkill}
     * POJOs (starter no longer imports the SDK spec).
     */
    public A2aAgentCardBuilder skillsLocal(List<com.openjiuwen.extensions.a2a.spec.AgentSkill> localSkills) {
        if (localSkills == null || localSkills.isEmpty()) {
            this.skills = List.of();
        } else {
            List<AgentSkill> mapped = new ArrayList<>(localSkills.size());
            for (com.openjiuwen.extensions.a2a.spec.AgentSkill skill : localSkills) {
                if (skill != null) {
                    mapped.add(A2aSpecConverter.toSdkSkill(skill));
                }
            }
            this.skills = List.copyOf(mapped);
        }
        return this;
    }

    public AgentCard build(A2aAgentHandler handler, DeploymentProperties deployment) {
        if (handler == null) {
            throw new IllegalArgumentException("A2aAgentHandler is required");
        }
        if (deployment == null) {
            throw new IllegalArgumentException("DeploymentProperties is required");
        }
        // Sink the card factory to rust (JniA2aServer.nativeBuildJsonRpcCard):
        // JNI only passes data through; the rust sdk_agent_card_factory applies
        // the shared defaults and returns the full wire map, which this shell
        // rehydrates into the SDK record.
        Map<String, Object> inputs = new LinkedHashMap<>();
        inputs.put("name", resolveText(name, handler.getAgentName(), "unknown"));
        inputs.put("description", resolveText(description, handler.getAgentDescription(), ""));
        inputs.put("version", version);
        inputs.put("jsonRpcUrl", deployment.resolveJsonRpcUrl());
        inputs.put("inputModes", defaultInputModes);
        inputs.put("outputModes", defaultOutputModes);
        inputs.put("skills", resolveSkills());
        inputs.put("capabilities", capabilities);
        return rehydrateAgentCard(JniA2aServer.buildJsonRpcCard(inputs));
    }

    @SuppressWarnings("unchecked")
    private static AgentCard rehydrateAgentCard(Map<String, Object> map) {
        Map<String, Object> capsMap = (Map<String, Object>) map.get("capabilities");
        AgentCapabilities caps = AgentCapabilities.builder()
                .streaming(capsMap != null && Boolean.TRUE.equals(capsMap.get("streaming")))
                .pushNotifications(capsMap != null && Boolean.TRUE.equals(capsMap.get("pushNotifications")))
                .extendedAgentCard(capsMap != null && Boolean.TRUE.equals(capsMap.get("extendedAgentCard")))
                .build();
        List<AgentSkill> skills = new ArrayList<>();
        Object skillsRaw = map.get("skills");
        if (skillsRaw instanceof List<?> list) {
            for (Object item : list) {
                if (!(item instanceof Map<?, ?> raw)) {
                    continue;
                }
                Map<String, Object> sm = (Map<String, Object>) raw;
                skills.add(AgentSkill.builder()
                        .id(strOrNull(sm.get("id")))
                        .name(strOrNull(sm.get("name")))
                        .description(strOrNull(sm.get("description")))
                        .tags(strListOrEmpty(sm.get("tags")))
                        .examples(strListOrEmpty(sm.get("examples")))
                        .inputModes(strListOrEmpty(sm.get("inputModes")))
                        .outputModes(strListOrEmpty(sm.get("outputModes")))
                        .build());
            }
        }
        List<AgentInterface> interfaces = new ArrayList<>();
        Object ifacesRaw = map.get("supported_interfaces");
        if (ifacesRaw instanceof List<?> list) {
            for (Object item : list) {
                if (!(item instanceof Map<?, ?> raw)) {
                    continue;
                }
                Map<String, Object> im = (Map<String, Object>) raw;
                interfaces.add(new AgentInterface(
                        strOrNull(im.get("protocolBinding")), strOrNull(im.get("url"))));
            }
        }
        return AgentCard.builder()
                .name(strOrNull(map.get("name")))
                .description(strOrNull(map.get("description")))
                .version(strOrNull(map.get("version")))
                .url(strOrNull(map.get("url")))
                .preferredTransport(strOrNull(map.get("preferred_transport")))
                .supportedInterfaces(interfaces)
                .capabilities(caps)
                .defaultInputModes(strListOrEmpty(map.get("default_input_modes")))
                .defaultOutputModes(strListOrEmpty(map.get("default_output_modes")))
                .skills(skills)
                .build();
    }

    private static String strOrNull(Object value) {
        if (value == null) {
            throw new IllegalStateException("strOrNull() returned no value");
        }
        return String.valueOf(value);
    }

    @SuppressWarnings("unchecked")
    private static List<String> strListOrEmpty(Object value) {
        if (!(value instanceof List<?> list)) {
            return List.of();
        }
        List<String> out = new ArrayList<>();
        for (Object item : list) {
            out.add(String.valueOf(item));
        }
        return out;
    }

    private static String resolveText(String primary, String secondary, String fallback) {
        if (primary != null && !primary.isBlank()) {
            return primary;
        }
        if (secondary != null && !secondary.isBlank()) {
            return secondary;
        }
        return fallback;
    }

    private List<AgentSkill> resolveSkills() {
        return skills == null ? List.of() : new ArrayList<>(skills);
    }
}
