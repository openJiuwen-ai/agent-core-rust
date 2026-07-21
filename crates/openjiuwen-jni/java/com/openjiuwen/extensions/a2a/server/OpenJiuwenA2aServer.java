/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.extensions.a2a.server.registry.AgentRegistry;
import com.openjiuwen.extensions.a2a.server.registry.AgentRegistryService;
import com.openjiuwen.extensions.a2a.server.transport.JsonRpcTransportWrapper;
import com.openjiuwen.extensions.a2a.server.transport.TransportProperties;
import org.a2aproject.sdk.server.requesthandlers.RequestHandler;
import org.a2aproject.sdk.server.tasks.TaskStore;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.transport.jsonrpc.handler.JSONRPCHandler;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.HashSet;
import java.util.LinkedList;
import java.util.List;
import java.util.Set;
import java.util.concurrent.Executor;
import java.util.concurrent.Executors;

/**
 * openJiuwen A2A server assembly entry, mirroring AgentScope's {@code AgentScopeA2aServer}.
 */
public class OpenJiuwenA2aServer {

    private static final Logger LOG = LoggerFactory.getLogger(OpenJiuwenA2aServer.class);

    private final A2aAgentHandler handler;
    private final AgentCard agentCard;
    private final OpenJiuwenA2aRequestHandler requestHandlerHolder;
    private final JsonRpcTransportWrapper jsonRpcTransportWrapper;
    private final AgentRegistryService agentRegistryService;
    private final Set<TransportProperties> transportProperties;
    private volatile boolean endpointReady;

    private OpenJiuwenA2aServer(Builder builder) {
        this.handler = builder.handler;
        this.agentCard = builder.agentCard;
        this.requestHandlerHolder = builder.requestHandlerHolder;
        this.jsonRpcTransportWrapper = builder.jsonRpcTransportWrapper;
        this.agentRegistryService = builder.agentRegistryService;
        this.transportProperties = builder.transportProperties;
    }

    public AgentCard getAgentCard() {
        return agentCard;
    }

    /**
     * Stage A 4.1: return the local spec {@code com.openjiuwen.extensions.a2a.spec.AgentCard}
     * POJO (aligned with the Rust LF SDK wire) so the Spring Boot starter's
     * {@code AgentCardController} no longer depends on the SDK spec. The SDK
     * {@link AgentCard} is still built for the JSON-RPC handler (stage B removes it).
     */
    public com.openjiuwen.extensions.a2a.spec.AgentCard getLocalAgentCard() {
        return com.openjiuwen.extensions.a2a.spec.A2aSpecConverter.toLocalCard(agentCard);
    }

    public A2aAgentHandler getHandler() {
        return handler;
    }

    public JsonRpcTransportWrapper getJsonRpcTransportWrapper() {
        return jsonRpcTransportWrapper;
    }

    public void postEndpointReady() {
        endpointReady = true;
        LOG.info("openJiuwen A2A server endpoint is ready at {}", resolveEndpoint(agentCard));
        agentRegistryService.register(agentCard, transportProperties);
    }

    public void shutdown() {
        if (requestHandlerHolder != null) {
            requestHandlerHolder.shutdown();
        }
    }

    public boolean isEndpointReady() {
        return endpointReady;
    }

    public static Builder builder(A2aAgentHandler handler) {
        return new Builder(handler);
    }

    public static Builder builder(String agentId) {
        return new Builder(new RunnerA2aAgentHandler(agentId));
    }

    private static String resolveEndpoint(AgentCard card) {
        if (card.url() != null && !card.url().isBlank()) {
            return card.url();
        }
        if (card.supportedInterfaces() != null && !card.supportedInterfaces().isEmpty()) {
            return card.supportedInterfaces().get(0).url();
        }
        return "unknown";
    }

    public static final class Builder {
        private final A2aAgentHandler handler;
        private DeploymentProperties deploymentProperties;
        private A2aAgentCardBuilder cardBuilder = A2aAgentCardBuilder.builder();
        private AgentCard agentCard;
        private OpenJiuwenA2aRequestHandler requestHandlerHolder;
        private JsonRpcTransportWrapper jsonRpcTransportWrapper;
        private Executor executor = Executors.newCachedThreadPool();
        private final Set<TransportProperties> supportedTransports = new HashSet<>();
        private final List<AgentRegistry> agentRegistries = new LinkedList<>();
        private AgentRegistryService agentRegistryService;
        private Set<TransportProperties> transportProperties = Set.of();
        private TaskStore taskStore;

        private Builder(A2aAgentHandler handler) {
            this.handler = handler;
        }

        public Builder deploymentProperties(DeploymentProperties deploymentProperties) {
            this.deploymentProperties = deploymentProperties;
            return this;
        }

        public Builder cardBuilder(A2aAgentCardBuilder cardBuilder) {
            this.cardBuilder = cardBuilder;
            return this;
        }

        public Builder executor(Executor executor) {
            this.executor = executor;
            return this;
        }

        public Builder withTransport(TransportProperties transportProperties) {
            this.supportedTransports.add(transportProperties);
            return this;
        }

        public Builder withAgentRegistry(AgentRegistry agentRegistry) {
            this.agentRegistries.add(agentRegistry);
            return this;
        }

        public Builder taskStore(TaskStore taskStore) {
            this.taskStore = taskStore;
            return this;
        }

        public OpenJiuwenA2aServer build() {
            if (deploymentProperties == null) {
                throw new IllegalArgumentException("DeploymentProperties is required");
            }
            if (supportedTransports.isEmpty()) {
                LOG.warn("No supported transports configured, using default JSONRPC transport");
                supportedTransports.add(
                        TransportProperties.builder("JSONRPC")
                                .host(deploymentProperties.resolveTransportHost())
                                .port(deploymentProperties.port())
                                .path(deploymentProperties.resolveTransportPath())
                                .build());
            }
            transportProperties = Set.copyOf(supportedTransports);
            agentRegistryService = new AgentRegistryService(agentRegistries);
            agentCard = cardBuilder.build(handler, deploymentProperties);
            OpenJiuwenA2aAgentExecutor agentExecutor = new OpenJiuwenA2aAgentExecutor(handler);
            OpenJiuwenA2aRequestHandler.Builder requestHandlerBuilder = OpenJiuwenA2aRequestHandler.builder()
                    .agentExecutor(agentExecutor)
                    .executor(executor);
            if (taskStore != null) {
                requestHandlerBuilder.taskStore(taskStore);
            }
            requestHandlerHolder = requestHandlerBuilder.build();
            RequestHandler requestHandler = requestHandlerHolder.getRequestHandler();
            JSONRPCHandler jsonRpcHandler = new JSONRPCHandler(agentCard, requestHandler, executor);
            jsonRpcTransportWrapper = new JsonRpcTransportWrapper(jsonRpcHandler);
            return new OpenJiuwenA2aServer(this);
        }
    }
}
