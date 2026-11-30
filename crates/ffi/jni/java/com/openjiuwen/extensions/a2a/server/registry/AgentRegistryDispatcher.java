/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.registry;

import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.extensions.a2a.server.transport.TransportProperties;
import org.a2aproject.sdk.spec.AgentCard;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Set;

/** 将一次 Agent 注册分发到一个或多个注册中心。 */
final class AgentRegistryDispatcher {

    private static final Logger LOGGER =
            LoggerFactory.getLogger(AgentRegistryService.class);

    private final List<AgentRegistry> registries;

    AgentRegistryDispatcher(List<AgentRegistry> registries) {
        this.registries = registries == null ? List.of() : registries;
    }

    void dispatch(AgentCard agentCard, Set<TransportProperties> transportProperties) {
        if (agentCard == null || transportProperties == null || transportProperties.isEmpty()) {
            return;
        }

        Registration registration = new Registration(
                agentCard,
                unmodifiableSnapshot(transportProperties));
        LOGGER.info("Start to auto register agent {} into registries.", registration.agentName());
        for (AgentRegistry registry : registries) {
            registerWith(registry, registration);
        }
    }

    private void registerWith(AgentRegistry registry, Registration registration) {
        String registryName = registry.registryName();
        LOGGER.info(
                "Auto register agent {} into registry {}.",
                registration.agentName(),
                registryName);
        // 单个注册中心失败不能中断其余注册中心的注册，失败原因在这里记录并继续。
        Throwable failure = ExceptionBoundary.attemptRun(
                "a2a.registry.register",
                () -> registry.register(registration.agentCard(), registration.transports()));
        if (failure == null) {
            LOGGER.info(
                    "Auto register agent {} into registry {} successfully.",
                    registration.agentName(),
                    registryName);
        } else {
            LOGGER.error(
                    "Auto register agent {} into registry {} failed.",
                    registration.agentName(),
                    registryName,
                    failure);
        }
    }

    private static List<TransportProperties> unmodifiableSnapshot(
            Set<TransportProperties> transportProperties) {
        return Collections.unmodifiableList(new ArrayList<>(transportProperties));
    }

    private record Registration(
            AgentCard agentCard, String agentName, List<TransportProperties> transports) {

        private Registration(AgentCard agentCard, List<TransportProperties> transports) {
            this(agentCard, agentCard.name(), transports);
        }
    }
}
