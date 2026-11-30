/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClient;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig;
import com.openjiuwen.core.duplexagent.DuplexAsyncDelegationHandoff;
import com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniA2aClient;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Iterator;
import java.util.Map;

/**
 * A2A remote client backed by the native Rust a2a client (via {@link JniA2aClient}).
 *
 * <p>This class is now a thin data source: the rust remote-agent facade calls
 * {@link #resolveEndpointPair()} once per invoke (on the session thread — the
 * {@code agentCardResolver} reads thread-local session state) and drives the
 * pure-Rust {@code A2aRemoteClient}/{@code LfA2aClient} itself. The
 * Java-legacy pull-mode poll loop ({@code invoke}/{@code invokeStreaming}/
 * {@code stream}) was retired — the interface methods stub out with
 * {@link UnsupportedOperationException}. {@link #cancelTask} is native
 * (Rust {@code tasks/cancel} via {@link JniA2aClient}).
 *
 * <p>Instantiate via {@link com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientFactory#createA2a}
 * or the {@link RemoteClientConfig} constructors. Connections are opened per invoke; there is no
 * separate connect/disconnect lifecycle.
 */
public class A2ARemoteClient implements RemoteClient {

    private static final Logger LOG = LoggerFactory.getLogger(A2ARemoteClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final String endpoint;
    private final Map<String, Object> card;
    private final DiscoveryRequest discoveryRequest;

    private volatile JniA2aClient activeJniClient;
    private volatile String activeTaskId;

    public A2ARemoteClient(
            RemoteClientConfig config, com.openjiuwen.core.singleagent.schema.AgentCard card) {
        this(config, null, resolveCard(config, card));
    }

    public A2ARemoteClient(RemoteClientConfig config) {
        this(config, resolveDiscoveryRequest(config));
    }

    private A2ARemoteClient(RemoteClientConfig config, DiscoveryRequest discoveryRequest) {
        this.discoveryRequest = discoveryRequest;
        if (discoveryRequest != null) {
            this.endpoint = config != null ? config.getUrl() : null;
            this.card = resolveDiscoveryCard(discoveryRequest);
            return;
        }
        com.openjiuwen.core.singleagent.schema.AgentCard card = resolveCard(config, null);
        if (card == null) {
            throw new IllegalArgumentException("card is not openjiuwen agent card");
        }
        this.endpoint = config != null ? config.getUrl() : null;
        Map<String, Object> a2aCardMap = convertToA2aCardMap(card, endpoint);
        if (a2aCardMap.isEmpty()) {
            throw new IllegalArgumentException("failed to convert openjiuwen agent card to a2a agent card");
        }
        this.card = a2aCardMap;
    }

    private A2ARemoteClient(
            RemoteClientConfig config,
            DiscoveryRequest discoveryRequest,
            com.openjiuwen.core.singleagent.schema.AgentCard card) {
        this.discoveryRequest = discoveryRequest;
        if (card == null) {
            throw new IllegalArgumentException("card is not openjiuwen agent card");
        }
        this.endpoint = config != null ? config.getUrl() : null;
        Map<String, Object> a2aCardMap = convertToA2aCardMap(card, endpoint);
        if (a2aCardMap.isEmpty()) {
            throw new IllegalArgumentException("failed to convert openjiuwen agent card to a2a agent card");
        }
        this.card = a2aCardMap;
    }

    @Override
    public void start() {
        // RemoteAgent lifecycle hook; native clients are created per invoke.
    }

    @Override
    public void stop() {
        JniA2aClient client = activeJniClient;
        if (client != null) {
            try {
                client.destroy();
            } catch (Throwable t) {
                LOG.debug("A2ARemoteClient.stop: native destroy ignored: {}", t.toString());
            }
            activeJniClient = null;
        }
    }

    @Override
    public boolean isStarted() {
        return true;
    }

    /**
     * Retired: the Java-legacy pull-mode invoke was removed; the rust
     * remote-agent facade drives the pure-Rust client (see class doc).
     */
    @Override
    public Map<String, Object> invoke(Map<String, Object> inputs, Double timeoutSeconds) {
        throw new UnsupportedOperationException(
                "legacy A2A invoke retired; use StreamingRemoteAgent native path");
    }

    public boolean cancelTask(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            LOG.warn("No A2A task id to cancel");
            return false;
        }
        Map<String, Object> effectiveCard = resolveEffectiveCard();
        if (!A2aClientSpecMapper.hasResolvableUrl(effectiveCard)) {
            return false;
        }
        String jsonRpcUrl = A2aClientSpecMapper.normalizeJsonRpcUrl(
                A2aClientSpecMapper.resolveServiceBaseUrl(effectiveCard));
        float timeoutSec = (float) resolveStreamingWaitTimeoutSeconds();
        JniA2aClient jniClient = new JniA2aClient(jsonRpcUrl);
        try {
            return jniClient.cancelTask(taskId, timeoutSec);
        } finally {
            try {
                jniClient.destroy();
            } catch (Throwable t) {
                LOG.debug("A2ARemoteClient.cancelTask: native destroy ignored: {}", t.toString());
            }
        }
    }

    /**
     * Resolve the per-invoke endpoint pair on the CALLING thread:
     * {@code {jsonRpcUrl, serviceBaseUrl}}. The rust transport provider calls
     * this once per invoke — the {@code agentCardResolver} reads thread-local
     * session state, so it must run on the Java session thread. Both elements
     * are {@code null} when the card has no resolvable url.
     */
    public String[] resolveEndpointPair() {
        Map<String, Object> effectiveCard = resolveEffectiveCard();
        if (!A2aClientSpecMapper.hasResolvableUrl(effectiveCard)) {
            return new String[]{null, null};
        }
        String baseUrl = A2aClientSpecMapper.resolveServiceBaseUrl(effectiveCard);
        return new String[]{A2aClientSpecMapper.normalizeJsonRpcUrl(baseUrl), baseUrl};
    }

    /**
     * Retired: the Java-legacy pull-mode stream was removed; the rust
     * remote-agent facade drives the pure-Rust client (see class doc).
     */
    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Double timeoutSeconds) {
        throw new UnsupportedOperationException(
                "legacy A2A stream retired; use StreamingRemoteAgent native path");
    }

    static long resolveStreamingWaitTimeoutSeconds() {
        // L1 的发现/取消请求不加载 Duplex 宿主，使用协议客户端的默认等待上限。
        // L2/Full 继续读取既有的后台委派超时配置，保持桌面端原有行为。
        long timeoutSeconds = 600L;
        // ANDROID_PROFILE_BEGIN:l2
        timeoutSeconds = DuplexAsyncDelegationHandoff.resolveDeferredHandoffTimeoutSeconds();
        // ANDROID_PROFILE_END
        return timeoutSeconds;
    }

    private static com.openjiuwen.core.singleagent.schema.AgentCard resolveCard(
            RemoteClientConfig config, com.openjiuwen.core.singleagent.schema.AgentCard explicitCard) {
        if (explicitCard != null) {
            return explicitCard;
        }
        Object candidate = config != null && config.getKwargs() != null ? config.getKwargs().get("card") : null;
        return candidate instanceof com.openjiuwen.core.singleagent.schema.AgentCard agentCard ? agentCard : null;
    }

    private static DiscoveryRequest resolveDiscoveryRequest(RemoteClientConfig config) {
        if (config == null || config.getKwargs() == null) {
            return null;
        }
        Object resolverCandidate = config.getKwargs().get("agentCardResolver");
        if (!(resolverCandidate instanceof AgentCardResolver resolver)) {
            return null;
        }
        String agentName = config.getId();
        Object explicitName = config.getKwargs().get("agentName");
        if (explicitName != null && !String.valueOf(explicitName).isBlank()) {
            agentName = String.valueOf(explicitName);
        }
        if (agentName == null || agentName.isBlank()) {
            throw new IllegalArgumentException("agentName or config.id is required when using agentCardResolver");
        }
        return new DiscoveryRequest(agentName, resolver);
    }

    private record DiscoveryRequest(String agentName, AgentCardResolver resolver) {
    }

    private Map<String, Object> resolveEffectiveCard() {
        if (discoveryRequest == null) {
            return card;
        }
        return resolveDiscoveryCard(discoveryRequest);
    }

    private static Map<String, Object> resolveDiscoveryCard(DiscoveryRequest discoveryRequest) {
        return A2aClientSpecMapper.fromAgentCard(
                discoveryRequest.resolver().getAgentCard(discoveryRequest.agentName()));
    }

    /**
     * Convert a native openjiuwen AgentCard to the A2A agent card map by
     * delegating to Rust ({@link JniA2aClient#toA2aAgentCardMap}) — the JNI
     * layer only marshals data; the conversion logic lives in
     * {@code openjiuwen_agent_card_to_a2a} (rust core).
     */
    private static Map<String, Object> convertToA2aCardMap(
            com.openjiuwen.core.singleagent.schema.AgentCard card, String endpoint) {
        String cardJson;
        try {
            cardJson = MAPPER.writeValueAsString(card);
        } catch (Exception e) {
            LOG.warn("A2ARemoteClient: serialize openjiuwen agent card failed: {}", e.toString());
            return new java.util.LinkedHashMap<>();
        }
        return JniA2aClient.toA2aAgentCardMap(cardJson, endpoint == null ? "" : endpoint);
    }
}
