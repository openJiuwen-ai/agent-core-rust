/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.registry;

import com.openjiuwen.extensions.a2a.server.transport.TransportProperties;
import org.a2aproject.sdk.spec.AgentCard;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.stream.Collectors;

/**
 * Registers an agent into all configured registries when the server endpoint is ready.
 */
public class AgentRegistryService {

    private static final Logger LOG = LoggerFactory.getLogger(AgentRegistryService.class);

    private final List<AgentRegistry> agentRegistries;

    public AgentRegistryService(List<AgentRegistry> agentRegistries) {
        this.agentRegistries = agentRegistries != null ? agentRegistries : List.of();
    }

    public void register(AgentCard agentCard, Set<TransportProperties> transportProperties) {
        if (agentCard == null || transportProperties == null || transportProperties.isEmpty()) {
            return;
        }
        LOG.info("Start to auto register agent {} into registries.", agentCard.name());
        // Stream.toList() is API 34; an unmodifiable view over a freshly collected
        // list keeps the same "unmodifiable, null-tolerant" contract on minSdk 26.
        List<TransportProperties> transportList =
                Collections.unmodifiableList(
                        transportProperties.stream().collect(Collectors.toList()));
        for (AgentRegistry registry : agentRegistries) {
            register(agentCard, transportList, registry);
        }
    }

    private void register(
            AgentCard agentCard,
            List<TransportProperties> transportProperties,
            AgentRegistry agentRegistry) {
        LOG.info(
                "Auto register agent {} into registry {}.",
                agentCard.name(),
                agentRegistry.registryName());
        try {
            agentRegistry.register(agentCard, transportProperties);
            LOG.info(
                    "Auto register agent {} into registry {} successfully.",
                    agentCard.name(),
                    agentRegistry.registryName());
        } catch (Exception e) {
            LOG.error(
                    "Auto register agent {} into registry {} failed.",
                    agentCard.name(),
                    agentRegistry.registryName(),
                    e);
        }
    }
}
