/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.registry;

import com.openjiuwen.extensions.a2a.server.transport.TransportProperties;
import org.a2aproject.sdk.spec.AgentCard;

import java.util.List;
import java.util.Set;

/**
 * 在 A2A 服务端点就绪后，将 Agent Card 写入已配置的注册中心。
 */
public class AgentRegistryService {

    private final AgentRegistryDispatcher dispatcher;

    /**
     * 创建注册服务。
     *
     * @param agentRegistries 目标注册中心，允许为 {@code null}
     */
    public AgentRegistryService(List<AgentRegistry> agentRegistries) {
        this.dispatcher = new AgentRegistryDispatcher(agentRegistries);
    }

    /**
     * 将 Agent Card 和导出传输配置分发到所有注册中心。
     *
     * @param agentCard Agent Card
     * @param transportProperties 导出的传输配置
     */
    public void register(AgentCard agentCard, Set<TransportProperties> transportProperties) {
        dispatcher.dispatch(agentCard, transportProperties);
    }
}
