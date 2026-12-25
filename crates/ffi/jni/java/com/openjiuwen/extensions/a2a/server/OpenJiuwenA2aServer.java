/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.extensions.a2a.server.registry.AgentRegistry;
import com.openjiuwen.extensions.a2a.server.registry.AgentRegistryService;
import com.openjiuwen.extensions.a2a.server.tasks.A2aTaskStore;
import com.openjiuwen.extensions.a2a.server.transport.JsonRpcTransportWrapper;
import com.openjiuwen.extensions.a2a.server.transport.TransportProperties;
import org.a2aproject.sdk.spec.AgentCapabilities;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.spec.AgentSkill;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.HashSet;
import java.util.LinkedList;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Consumer;

/**
 * openJiuwen A2A server assembly entry — **thin shell**.
 *
 * <p>The SDK {@code JSONRPCHandler} + {@code OpenJiuwenA2aRequestHandler} +
 * {@code OpenJiuwenA2aAgentExecutor} assembly (the legacy Java transport
 * dispatch + settle path) is sunk to Rust
 * ({@code openjiuwen_core::extension::a2a::json_rpc_dispatch::handle_jsonrpc_request}
 * backed by a cached {@code DefaultRequestHandler<RustA2aExecutor,
 * InMemoryTaskStore>}). The Rust dispatch is driven over JNI by the thin
 * {@link JsonRpcTransportWrapper} (built here with the agent id resolved from
 * the {@link A2aAgentHandler}), so this class now only assembles the published
 * {@link AgentCard} + the agent registry wiring — the HTTP transport is owned
 * by the Spring controller ({@code A2aJsonRpcController}).
 *
 * <p>The builder surface is unchanged so {@code OpenJiuwenA2aAutoConfiguration}
 * keeps building the server the same way; only {@code build()} swaps the
 * transport executor from the SDK Java path to the Rust/JNI path. When the
 * Spring auto-config injects a {@code RedisA2aTaskStore} via
 * {@code taskStore(...)}, {@code build()} forwards its redis url to Rust
 * ({@code JniA2aServer.setTaskStore}) so the cached
 * {@code DefaultRequestHandler} swaps its {@code InMemoryTaskStore} for the
 * Rust {@code RedisA2aTaskStore} (cross-pod task resume). Other
 * {@code A2aTaskStore} impls fall back to the in-memory default.
 */
public class OpenJiuwenA2aServer {

    private static final Logger LOG = LoggerFactory.getLogger(OpenJiuwenA2aServer.class);

    private final A2aAgentHandler handler;
    private final AgentCard agentCard;
    private final JsonRpcTransportWrapper jsonRpcTransportWrapper;
    private final AgentRegistryService agentRegistryService;
    private final Set<TransportProperties> transportProperties;
    private final AtomicBoolean endpointReady = new AtomicBoolean();

    private OpenJiuwenA2aServer(Builder builder) {
        this.handler = builder.handler;
        this.agentCard = builder.agentCard;
        this.jsonRpcTransportWrapper = builder.jsonRpcTransportWrapper;
        this.agentRegistryService = builder.agentRegistryService;
        this.transportProperties = builder.transportProperties;
    }

    public AgentCard getAgentCard() {
        return agentCard;
    }

    public A2aAgentHandler getHandler() {
        return handler;
    }

    public JsonRpcTransportWrapper getJsonRpcTransportWrapper() {
        return jsonRpcTransportWrapper;
    }

    public void postEndpointReady() {
        if (!endpointReady.compareAndSet(false, true)) {
            return;
        }
        LOG.info("openJiuwen A2A server endpoint is ready at {}", resolveEndpoint(agentCard));
        agentRegistryService.register(agentCard, transportProperties);
    }

    public void shutdown() {
        // Rust dispatch handler is cached per agent id and torn down with the JNI
        // runtime; nothing extra to stop for the Spring + nativeHandleRequest path.
    }

    public boolean isEndpointReady() {
        return endpointReady.get();
    }

    public static Builder builder(A2aAgentHandler handler) {
        return new Builder(handler);
    }

    public static Builder builder(String agentId) {
        return new Builder(new RunnerA2aAgentHandler(agentId));
    }

    /**
     * Plain card fields for {@link #create} without exposing {@link A2aAgentCardBuilder}.
     * Aligned with Java gold {@code CardSpec}.
     */
    public record CardSpec(
            String name,
            String description,
            String version,
            List<String> defaultInputModes,
            List<String> defaultOutputModes,
            AgentCapabilities capabilities,
            List<AgentSkill> skills) {

        public CardSpec {
            defaultInputModes = defaultInputModes == null ? null : List.copyOf(defaultInputModes);
            defaultOutputModes = defaultOutputModes == null ? null : List.copyOf(defaultOutputModes);
            skills = skills == null ? List.of() : List.copyOf(skills);
        }

        void applyTo(A2aAgentCardBuilder cardBuilder) {
            if (name != null) {
                cardBuilder.name(name);
            }
            if (description != null) {
                cardBuilder.description(description);
            }
            if (version != null) {
                cardBuilder.version(version);
            }
            if (defaultInputModes != null) {
                cardBuilder.defaultInputModes(defaultInputModes);
            }
            if (defaultOutputModes != null) {
                cardBuilder.defaultOutputModes(defaultOutputModes);
            }
            if (capabilities != null) {
                cardBuilder.capabilities(capabilities);
            }
            cardBuilder.skills(skills);
        }
    }

    /** 端口、可选监听地址和服务上下文路径。 */
    public record Endpoint(int port, String address, String contextPath) {
    }

    /**
     * 兼容按端口、地址和上下文路径分别传参的宿主，卡片与任务存储沿用主工厂的默认规则。
     *
     * @param agentId 已注册的非空 Agent 标识
     * @param port 服务端口
     * @param address 监听地址，可为空
     * @param contextPath 服务上下文路径，可为空
     * @param cardSpec 可选的 Agent Card 配置
     * @param taskStore 可选的任务存储
     * @param registries 可选的注册中心
     * @return 使用相同监听参数构造的服务
     * @throws IllegalArgumentException 当 agentId 为空时抛出
     * @deprecated 新调用方使用 {@link #create(String, Endpoint, CardSpec, A2aTaskStore, Iterable)}。
     */
    @Deprecated
    public static OpenJiuwenA2aServer create(
            String agentId, int port, String address, String contextPath,
            CardSpec cardSpec, A2aTaskStore taskStore,
            Iterable<? extends AgentRegistry> registries) {
        return create(agentId, new Endpoint(port, address, contextPath), cardSpec, taskStore, registries);
    }

    /**
     * Default Spring / demo path: builds a {@link RunnerA2aAgentHandler} for {@code agentId}
     * so callers need not touch {@link A2aAgentHandler}.
     */
    public static OpenJiuwenA2aServer create(
            String agentId,
            Endpoint endpoint,
            CardSpec cardSpec,
            A2aTaskStore taskStore,
            Iterable<? extends AgentRegistry> registries) {
        if (agentId == null || agentId.isBlank()) {
            throw new IllegalArgumentException("agentId is required");
        }
        return create(new RunnerA2aAgentHandler(agentId), endpoint, cardSpec, taskStore, registries);
    }

    /**
     * Card-spec factory: applies {@code cardSpec} to a fresh
     * {@link A2aAgentCardBuilder} (via {@link CardSpec#applyTo}) then delegates
     * to the {@link java.util.function.Consumer}-based factory.
     */
    public static OpenJiuwenA2aServer create(
            A2aAgentHandler handler,
            Endpoint endpoint,
            CardSpec cardSpec,
            A2aTaskStore taskStore,
            Iterable<? extends AgentRegistry> registries) {
        Consumer<A2aAgentCardBuilder> cardConfigurer =
                cardSpec == null ? null : cardSpec::applyTo;
        return create(handler, endpoint, cardConfigurer, taskStore, registries);
    }

    /**
     * Full factory — faithful port of the cockpit {@code create(...,Consumer,
     * ...)}: validate handler → build {@link DeploymentProperties} from
     * endpoint → apply {@code cardConfigurer} to a fresh
     * {@link A2aAgentCardBuilder} → assemble via {@link #builder(A2aAgentHandler)}
     * with deploymentProperties/cardBuilder/optional taskStore/optional
     * registries → {@link Builder#build()}.
     */
    public static OpenJiuwenA2aServer create(
            A2aAgentHandler handler,
            Endpoint endpoint,
            Consumer<A2aAgentCardBuilder> cardConfigurer,
            A2aTaskStore taskStore,
            Iterable<? extends AgentRegistry> registries) {
        if (handler == null) {
            throw new IllegalArgumentException("handler is required");
        }
        DeploymentProperties.Builder dpBuilder = DeploymentProperties.builder().port(endpoint.port());
        if (endpoint.address() != null && !endpoint.address().isBlank()) {
            dpBuilder.host(endpoint.address());
        }
        if (endpoint.contextPath() != null) {
            dpBuilder.contextPath(endpoint.contextPath());
        }
        DeploymentProperties deploymentProperties = dpBuilder.build();
        A2aAgentCardBuilder cardBuilder = A2aAgentCardBuilder.builder();
        if (cardConfigurer != null) {
            cardConfigurer.accept(cardBuilder);
        }
        Builder b = builder(handler)
                .deploymentProperties(deploymentProperties)
                .cardBuilder(cardBuilder);
        if (taskStore != null) {
            b.taskStore(taskStore);
        }
        if (registries != null) {
            for (AgentRegistry registry : registries) {
                if (registry != null) {
                    b.withAgentRegistry(registry);
                }
            }
        }
        return b.build();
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
        private JsonRpcTransportWrapper jsonRpcTransportWrapper;
        private final Set<TransportProperties> supportedTransports = new HashSet<>();
        private final List<AgentRegistry> agentRegistries = new LinkedList<>();
        private AgentRegistryService agentRegistryService;
        private Set<TransportProperties> transportProperties = Set.of();
        private com.openjiuwen.extensions.a2a.server.tasks.A2aTaskStore taskStore;

        private Builder(A2aAgentHandler handler) {
            this.handler = Objects.requireNonNull(handler, "handler");
        }

        public Builder deploymentProperties(DeploymentProperties deploymentProperties) {
            this.deploymentProperties = deploymentProperties;
            return this;
        }

        public Builder cardBuilder(A2aAgentCardBuilder cardBuilder) {
            this.cardBuilder = Objects.requireNonNull(cardBuilder, "cardBuilder");
            return this;
        }

        public Builder withTransport(TransportProperties transportProperties) {
            this.supportedTransports.add(Objects.requireNonNull(transportProperties, "transportProperties"));
            return this;
        }

        public Builder withAgentRegistry(AgentRegistry agentRegistry) {
            this.agentRegistries.add(Objects.requireNonNull(agentRegistry, "agentRegistry"));
            return this;
        }

        public Builder taskStore(A2aTaskStore taskStore) {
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
                                .supportTls(deploymentProperties.secure())
                                .build());
            }
            transportProperties = Set.copyOf(supportedTransports);
            agentRegistryService = new AgentRegistryService(agentRegistries);
            agentCard = cardBuilder.build(handler, deploymentProperties);
            String agentId = handler != null ? handler.getAgentId() : null;
            if (agentId == null || agentId.isBlank()) {
                throw new IllegalArgumentException(
                        "A2aAgentHandler.getAgentId() is required for Rust transport dispatch");
            }
            jsonRpcTransportWrapper = new JsonRpcTransportWrapper(agentId);
            // Chunk F: if the demo injected a RedisA2aTaskStore, forward its
            // redis url to Rust so the cached DefaultRequestHandler swaps its
            // InMemoryTaskStore for the Redis-backed one (cross-pod resume).
            // Other A2aTaskStore impls fall back to the Rust InMemoryTaskStore.
            if (taskStore instanceof com.openjiuwen.extensions.a2a.server.tasks.RedisA2aTaskStore redisStore) {
                String redisUrl = redisStore.getRedisUrl();
                if (redisUrl != null && !redisUrl.isBlank()) {
                    boolean ok = com.openjiuwen.jni.JniA2aServer.setTaskStore(agentId, redisUrl);
                    if (ok) {
                        LOG.info("A2A task store sunk to Rust Redis for agent '{}' (redis={})",
                                agentId, redisUrl);
                    } else {
                        LOG.warn("Rust RedisA2aTaskStore setup failed for agent '{}'; "
                                + "falling back to InMemoryTaskStore", agentId);
                    }
                }
            } else if (taskStore != null) {
                LOG.warn("A2aTaskStore {} configured but only RedisA2aTaskStore is sunk to Rust; "
                        + "using InMemoryTaskStore", taskStore.getClass().getSimpleName());
            }
            else {
                // 其余情况不处理
            }
            LOG.info("openJiuwen A2A server assembled with Rust/JNI transport dispatch for agent '{}'", agentId);
            return new OpenJiuwenA2aServer(this);
        }
    }
}
