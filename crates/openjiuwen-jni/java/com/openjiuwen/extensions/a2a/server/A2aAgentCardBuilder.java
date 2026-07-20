/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.extensions.a2a.common.A2aConstants;
import com.openjiuwen.extensions.a2a.common.A2aSdkAgentCardFactory;
import org.a2aproject.sdk.spec.AgentCapabilities;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.spec.AgentSkill;

import java.util.ArrayList;
import java.util.List;

/**
 * Builds SDK {@link AgentCard} instances for openJiuwen A2A server.
 */
public final class A2aAgentCardBuilder {

    private String name;
    private String description;
    private String version = A2aConstants.DEFAULT_VERSION;
    private List<String> defaultInputModes = A2aConstants.DEFAULT_INPUT_MODES;
    private List<String> defaultOutputModes = A2aConstants.DEFAULT_OUTPUT_MODES;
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

    public A2aAgentCardBuilder skills(List<AgentSkill> skills) {
        this.skills = skills == null ? List.of() : List.copyOf(skills);
        return this;
    }

    public AgentCard build(A2aAgentHandler handler, DeploymentProperties deployment) {
        if (handler == null) {
            throw new IllegalArgumentException("A2aAgentHandler is required");
        }
        if (deployment == null) {
            throw new IllegalArgumentException("DeploymentProperties is required");
        }
        return A2aSdkAgentCardFactory.buildJsonRpcCard(
                resolveText(name, handler.getAgentName(), "unknown"),
                resolveText(description, handler.getAgentDescription(), ""),
                version,
                deployment.resolveJsonRpcUrl(),
                defaultInputModes,
                defaultOutputModes,
                resolveSkills(),
                capabilities);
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
