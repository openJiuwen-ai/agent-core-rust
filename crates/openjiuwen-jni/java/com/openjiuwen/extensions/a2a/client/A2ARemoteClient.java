/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClient;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig;
import com.openjiuwen.core.singleagent.delegation.DeferredA2aHandoffSettle;
import com.openjiuwen.core.singleagent.delegation.PendingRemoteDelegationKeys;
import com.openjiuwen.extensions.a2a.common.A2AAgentCardAdapter;
import com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver;
import com.openjiuwen.extensions.a2a.common.A2ATransformer;
import com.openjiuwen.extensions.a2a.common.A2aTimingLog;
import org.a2aproject.sdk.client.Client;
import org.a2aproject.sdk.client.ClientEvent;
import org.a2aproject.sdk.client.config.ClientConfig;
import org.a2aproject.sdk.client.transport.jsonrpc.JSONRPCTransport;
import org.a2aproject.sdk.client.transport.jsonrpc.JSONRPCTransportConfig;
import org.a2aproject.sdk.spec.A2AClientException;
import org.a2aproject.sdk.spec.AgentCard;
import org.a2aproject.sdk.spec.CancelTaskParams;
import org.a2aproject.sdk.spec.Message;
import org.a2aproject.sdk.spec.TaskNotCancelableError;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

/**
 * A2A remote client backed directly by {@link org.a2aproject.sdk.client.Client} from the official SDK.
 *
 * <p>Instantiate via {@link com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientFactory#createA2a}
 * or the {@link RemoteClientConfig} constructors. TCP connections are opened per invoke; there is no
 * separate connect/disconnect lifecycle.
 */
public class A2ARemoteClient implements RemoteClient {

    private static final Logger LOG = LoggerFactory.getLogger(A2ARemoteClient.class);
    private static final long DEFAULT_TIMEOUT_SECONDS = 120L;

    private final String endpoint;
    private final Map<String, Object> card;
    private final DiscoveryRequest discoveryRequest;

    private volatile Client activeSdkClient;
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
        A2AAgentCardAdapter.A2aAgentCard a2aCard = convertToA2aCard(card, endpoint);
        if (a2aCard == null) {
            throw new IllegalArgumentException("failed to convert openjiuwen agent card to a2a agent card");
        }
        this.card = a2aCard.toMap();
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
        A2AAgentCardAdapter.A2aAgentCard a2aCard = convertToA2aCard(card, endpoint);
        if (a2aCard == null) {
            throw new IllegalArgumentException("failed to convert openjiuwen agent card to a2a agent card");
        }
        this.card = a2aCard.toMap();
    }

    @Override
    public void start() {
        // RemoteAgent lifecycle hook; SDK clients are created per invoke.
    }

    @Override
    public void stop() {
        Client client = activeSdkClient;
        if (client != null) {
            client.close();
            activeSdkClient = null;
        }
    }

    @Override
    public boolean isStarted() {
        return true;
    }

    @Override
    public Map<String, Object> invoke(Map<String, Object> inputs, Double timeoutSeconds) throws Exception {
        try {
            return invokeStreaming(inputs, null);
        } catch (RuntimeException e) {
            stop();
            throw e;
        }
    }

    public Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws Exception {
        try {
            if (!A2aClientSpecMapper.hasResolvableUrl(resolveEffectiveCard())) {
                return A2aEventResultMerger.merge(List.of());
            }
            return invokeStreamingViaSdk(inputs, onEvent);
        } catch (RuntimeException e) {
            stop();
            throw e;
        }
    }

    /**
     * Hook to enrich the wire A2A request map before it is converted to an SDK {@link Message}.
     * <p>
     * Subclasses may inject {@code message.metadata} (for example cloud session propagation)
     * without reimplementing the SDK streaming client.
     */
    protected Map<String, Object> enrichA2aRequest(
            Map<String, Object> a2aRequest, Map<String, Object> inputs) {
        return a2aRequest;
    }

    protected Message buildOutboundMessage(Map<String, Object> inputs) {
        Map<String, Object> a2aRequest = enrichA2aRequest(A2ATransformer.toA2aRequest(inputs), inputs);
        return A2aClientSpecMapper.toMessage(a2aRequest);
    }

    public boolean cancelTask(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            LOG.warn("No A2A task id to cancel");
            return false;
        }
        AgentCard agentCard = A2aClientSpecMapper.toAgentCard(resolveEffectiveCard());
        try (Client sdkClient = Client.builder(agentCard)
                .clientConfig(new ClientConfig.Builder().setStreaming(false).setPolling(false).build())
                .withTransport(JSONRPCTransport.class, new JSONRPCTransportConfig())
                .build()) {
            sdkClient.cancelTask(new CancelTaskParams(taskId), null);
            return true;
        } catch (A2AClientException e) {
            if (isTaskAlreadyTerminal(e)) {
                return true;
            }
            throw new RuntimeException("Failed to cancel A2A task " + taskId, e);
        }
    }

    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Double timeoutSeconds) throws Exception {
        List<Map<String, Object>> collected = new ArrayList<>();
        if (A2aClientSpecMapper.hasResolvableUrl(resolveEffectiveCard())) {
            invokeStreamingViaSdk(inputs, collected::add);
        }
        Iterator<Map<String, Object>> delegate = collected.iterator();
        long startedAt = System.nanoTime();
        return new Iterator<>() {
            @Override
            public boolean hasNext() {
                checkTimeout();
                boolean result = delegate.hasNext();
                checkTimeout();
                return result;
            }

            @Override
            public Object next() {
                checkTimeout();
                Object result = delegate.next();
                checkTimeout();
                return result;
            }

            private void checkTimeout() {
                if (timeoutSeconds == null) {
                    return;
                }
                double elapsedSeconds = (System.nanoTime() - startedAt) / 1_000_000_000.0;
                if (elapsedSeconds > timeoutSeconds) {
                    stop();
                    throw new RuntimeException(new TimeoutException("A2A stream timeout"));
                }
            }
        };
    }

    private Map<String, Object> invokeStreamingViaSdk(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) {
        Map<String, Object> effectiveCard = resolveEffectiveCard();
        AgentCard agentCard = A2aClientSpecMapper.toAgentCard(effectiveCard);
        Message message = buildOutboundMessage(inputs);
        List<Map<String, Object>> rawEvents = new ArrayList<>();
        CompletableFuture<Void> done = new CompletableFuture<>();
        activeTaskId = null;
        String agentName = resolveAgentName(effectiveCard);
        A2aTimingLog.Span timing = A2aTimingLog.clientSpan(agentName);
        timing.mark("invoke_start", A2aTimingLog.extra("resumeTaskId", message.taskId()));
        AtomicInteger eventCounter = new AtomicInteger();
        AtomicBoolean firstEventLogged = new AtomicBoolean();

        ClientConfig clientConfig = new ClientConfig.Builder()
                .setStreaming(true)
                .setPolling(false)
                .build();

        List<BiConsumer<ClientEvent, AgentCard>> consumers = new ArrayList<>();
        consumers.add((event, ignored) -> handleSdkEvent(
                event, rawEvents, onEvent, done, timing, eventCounter, firstEventLogged));

        try (Client sdkClient = Client.builder(agentCard)
                .clientConfig(clientConfig)
                .withTransport(JSONRPCTransport.class, new JSONRPCTransportConfig())
                .addConsumers(consumers)
                .streamingErrorHandler(done::completeExceptionally)
                .build()) {
            timing.mark("client_connected");
            activeSdkClient = sdkClient;
            sdkClient.sendMessage(message);
            timing.mark("message_sent");
            done.get(resolveStreamingWaitTimeoutSeconds(), TimeUnit.SECONDS);
            timing.complete("invoke_complete", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventCount", eventCounter.get())));
        } catch (ExecutionException e) {
            Throwable cause = e.getCause() != null ? e.getCause() : e;
            LOG.error("A2A streaming error from remote agent [{}] (taskId={})", endpoint, activeTaskId, cause);
            if (cause instanceof RuntimeException runtimeException) {
                throw runtimeException;
            }
            throw new RuntimeException("A2A client error", cause);
        } catch (TimeoutException e) {
            throw new RuntimeException("Timed out waiting for A2A response", e);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new RuntimeException("Interrupted while waiting for A2A response", e);
        } catch (A2AClientException e) {
            throw new RuntimeException("Failed to send A2A message", e);
        } finally {
            activeSdkClient = null;
        }
        Map<String, Object> merged = A2aEventResultMerger.merge(rawEvents);
        if (!merged.containsKey("task_id") && activeTaskId != null && !activeTaskId.isBlank()) {
            merged.put("task_id", activeTaskId);
        }
        merged.put(
                PendingRemoteDelegationKeys.REMOTE_BASE_URL,
                A2aClientSpecMapper.resolveServiceBaseUrl(effectiveCard));
        return merged;
    }

    private void handleSdkEvent(
            ClientEvent event,
            List<Map<String, Object>> rawEvents,
            Consumer<Map<String, Object>> onEvent,
            CompletableFuture<Void> done,
            A2aTimingLog.Span timing,
            AtomicInteger eventCounter,
            AtomicBoolean firstEventLogged) {
        A2aClientTaskSupport.extractTaskId(event).ifPresent(id -> activeTaskId = id);
        Map<String, Object> mapped = A2aClientSpecMapper.clientEventToMap(event);
        if (mapped.isEmpty()) {
            if (A2aClientTaskSupport.isTerminalClientEvent(event)) {
                timing.mark("terminal_empty_event", A2aTimingLog.extra("taskId", activeTaskId));
                done.complete(null);
            }
            return;
        }
        A2aClientTaskSupport.extractTaskId(mapped).ifPresent(id -> activeTaskId = id);
        int eventIndex = eventCounter.incrementAndGet();
        if (firstEventLogged.compareAndSet(false, true)) {
            timing.mark("first_event", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventIndex", eventIndex,
                    "eventKind", A2aClientTaskSupport.describeMappedEventKind(mapped))));
        }
        rawEvents.add(mapped);
        if (onEvent != null) {
            onEvent.accept(A2ATransformer.fromA2aResponse(mapped));
        }
        if (A2aClientTaskSupport.isTerminalClientEvent(event)) {
            timing.mark("terminal_event", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventIndex", eventIndex,
                    "eventKind", A2aClientTaskSupport.describeMappedEventKind(mapped))));
            done.complete(null);
            return;
        }
        // input-required is non-terminal in A2A, but for the caller it means "remote agent
        // suspended to ask the user" — release the blocking wait early so the prompt can be
        // surfaced to the user. The task stays in the remote TaskStore; a follow-up message
        // (same task id) resumes it. See OpenJiuwenA2aAgentExecutor.requiresInput emission.
        if (isInputRequiredEvent(mapped)) {
            timing.mark("input_required_release", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventIndex", eventIndex)));
            done.complete(null);
        }
    }

    private String resolveAgentName(Map<String, Object> effectiveCard) {
        Object name = effectiveCard.get("name");
        if (name != null && !String.valueOf(name).isBlank()) {
            return String.valueOf(name);
        }
        Object id = effectiveCard.get("id");
        return id != null && !String.valueOf(id).isBlank() ? String.valueOf(id) : "unknown";
    }

    @SuppressWarnings("unchecked")
    private static boolean isInputRequiredEvent(Map<String, Object> mapped) {
        Object statusUpdate = mapped.get("status_update");
        if (!(statusUpdate instanceof Map<?, ?> statusUpdateMap)) {
            return false;
        }
        Object status = ((Map<String, Object>) statusUpdateMap).get("status");
        if (!(status instanceof Map<?, ?> statusMap)) {
            return false;
        }
        Object state = ((Map<String, Object>) statusMap).get("state");
        return state != null && String.valueOf(state).toLowerCase().contains("input");
    }

    static long resolveStreamingWaitTimeoutSeconds() {
        return DeferredA2aHandoffSettle.resolveDeferredHandoffTimeoutSeconds();
    }

    @SuppressWarnings("unchecked")
    private static boolean isTaskAlreadyTerminal(A2AClientException error) {
        Throwable current = error;
        while (current != null) {
            if (current instanceof TaskNotCancelableError) {
                return true;
            }
            String message = current.getMessage();
            if (message != null && message.contains("Task cannot be canceled")) {
                return true;
            }
            current = current.getCause();
        }
        return false;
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

    private static A2AAgentCardAdapter.A2aAgentCard convertToA2aCard(
            com.openjiuwen.core.singleagent.schema.AgentCard card, String endpoint) {
        String interfaceUrl = null;
        if (endpoint != null && !endpoint.isBlank()) {
            String normalized = endpoint.endsWith("/") ? endpoint.substring(0, endpoint.length() - 1) : endpoint;
            interfaceUrl = normalized.endsWith("/a2a/jsonrpc")
                    ? normalized + "/"
                    : normalized + "/a2a/jsonrpc/";
        }
        return A2AAgentCardAdapter.toA2aAgentCard(
                card,
                List.of(),
                interfaceUrl,
                "JSONRPC",
                "1.0",
                null);
    }
}
