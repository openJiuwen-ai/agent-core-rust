/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClient;
import com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig;
import com.openjiuwen.core.duplexagent.JniRemoteToolColumn;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;
import com.openjiuwen.extensions.a2a.common.A2AAgentCardAdapter;
import com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver;
import com.openjiuwen.extensions.a2a.common.A2ATransformer;
import com.openjiuwen.extensions.a2a.common.A2aJsonTraceLog;
import com.openjiuwen.extensions.a2a.common.A2aTimingLog;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniA2aClient;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

/**
 * A2A remote client backed by the native Rust a2a client (via {@link JniA2aClient}).
 *
 * <p>Streaming invokes use the pull-mode JNI bridge: a Rust tokio task drives the remote
 * JSON-RPC stream into an mpsc channel, and the Java side polls normalized wire-map events
 * ({"task"|"message"|"status_update"|"artifact_update"}) one at a time.
 * {@link #cancelTask} is also native (Rust {@code tasks/cancel} via {@link JniA2aClient}).
 *
 * <p>Instantiate via {@link com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientFactory#createA2a}
 * or the {@link RemoteClientConfig} constructors. Connections are opened per invoke; there is no
 * separate connect/disconnect lifecycle.
 */
public class A2ARemoteClient implements RemoteClient {

    private static final Logger LOG = LoggerFactory.getLogger(A2ARemoteClient.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final long DEFAULT_TIMEOUT_SECONDS = 120L;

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
            return invokeStreamingViaNative(inputs, onEvent);
        } catch (RuntimeException e) {
            stop();
            throw e;
        }
    }

    /**
     * Hook to enrich the wire A2A request map before it is sent as the native
     * streaming request JSON (via {@link JniA2aClient}).
     * <p>
     * Subclasses may inject {@code message.metadata} (for example cloud session
     * propagation) without reimplementing the native streaming poll loop.
     */
    protected Map<String, Object> enrichA2aRequest(
            Map<String, Object> a2aRequest, Map<String, Object> inputs) {
        return a2aRequest;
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

    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Double timeoutSeconds) throws Exception {
        List<Map<String, Object>> collected = new ArrayList<>();
        if (A2aClientSpecMapper.hasResolvableUrl(resolveEffectiveCard())) {
            invokeStreamingViaNative(inputs, collected::add);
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

    private Map<String, Object> invokeStreamingViaNative(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) {
        Map<String, Object> effectiveCard = resolveEffectiveCard();
        String jsonRpcUrl = A2aClientSpecMapper.normalizeJsonRpcUrl(
                A2aClientSpecMapper.resolveServiceBaseUrl(effectiveCard));
        // Native path: pass flat host inputs ({query, conversation_id, ...}) to
        // Rust; build_send_message_request on the Rust side converts to the A2A
        // wire SendMessageRequest. Calling Java A2ATransformer.toA2aRequest here
        // would pre-convert to wire ({message:{parts:[{text:query}]}}), which
        // Rust then rejects as "a2a request missing 'query'" (double transform).
        Map<String, Object> a2aRequest = enrichA2aRequest(new java.util.LinkedHashMap<>(inputs), inputs);
        String requestJson;
        try {
            requestJson = MAPPER.writeValueAsString(a2aRequest);
        } catch (Exception e) {
            throw new RuntimeException("Failed to serialize A2A request", e);
        }

        List<Map<String, Object>> rawEvents = new ArrayList<>();
        activeTaskId = null;
        String agentName = resolveAgentName(effectiveCard);
        String outboundContextId = stringOrEmpty(a2aRequest.get("conversation_id"));
        if (outboundContextId.isBlank()) {
            outboundContextId = stringOrEmpty(a2aRequest.get("context_id"));
        }
        String outboundMessageId = stringOrEmpty(a2aRequest.get("message_id"));
        String outboundTaskId = stringOrEmpty(a2aRequest.get("task_id"));
        A2aTimingLog.Span timing = A2aTimingLog.clientSpan(agentName);
        timing.mark("invoke_start", A2aTimingLog.extra("resumeTaskId", a2aRequest.get("task_id")));
        AtomicInteger eventCounter = new AtomicInteger();
        AtomicBoolean firstEventLogged = new AtomicBoolean();

        float timeoutSec = (float) resolveStreamingWaitTimeoutSeconds();
        long pollTimeoutMs = Math.max(1000L, resolveStreamingWaitTimeoutSeconds() * 1000L);

        JniA2aClient jniClient = new JniA2aClient(jsonRpcUrl);
        activeJniClient = jniClient;
        long streamHandle = 0L;
        try {
            timing.mark("client_connected");
            A2aJsonTraceLog.logClientRequest(agentName, a2aRequest);
            streamHandle = jniClient.sendStreamingStart(requestJson, timeoutSec);
            if (streamHandle == 0L) {
                throw new RuntimeException("A2A native stream failed to start (endpoint=" + jsonRpcUrl + ")");
            }
            timing.mark("message_sent");
            A2aJsonTraceLog.logAssembledSaToDaOutbound(
                    agentName, outboundTaskId, outboundContextId, outboundMessageId, a2aRequest);
            while (true) {
                String eventJson = jniClient.pollEvent(streamHandle, pollTimeoutMs);
                if (eventJson == null || eventJson.isEmpty()) {
                    break; // stream ended or poll timed out (treated as overall wait timeout)
                }
                Map<String, Object> mapped = parseEventMap(eventJson);
                if (mapped == null || mapped.isEmpty()) {
                    continue;
                }
                if (handleNativeEvent(
                        mapped, rawEvents, onEvent, timing, eventCounter, firstEventLogged, agentName)) {
                    break;
                }
            }
            timing.complete("invoke_complete", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventCount", eventCounter.get())));
        } finally {
            if (streamHandle != 0L) {
                try {
                    jniClient.sendStreamingStop(streamHandle);
                } catch (Throwable t) {
                    LOG.debug("A2ARemoteClient: nativeSendStreamingStop ignored: {}", t.toString());
                }
            }
            try {
                jniClient.destroy();
            } catch (Throwable t) {
                LOG.debug("A2ARemoteClient: native destroy ignored: {}", t.toString());
            }
            activeJniClient = null;
        }

        Map<String, Object> merged = A2aEventResultMerger.merge(rawEvents);
        if (!merged.containsKey("task_id") && activeTaskId != null && !activeTaskId.isBlank()) {
            merged.put("task_id", activeTaskId);
        }
        merged.put(
                PendingRemoteDelegationKeys.REMOTE_BASE_URL,
                A2aClientSpecMapper.resolveServiceBaseUrl(effectiveCard));
        String mergedTaskId = activeTaskId;
        Object tid = merged.get("task_id");
        if (tid != null && !String.valueOf(tid).isBlank()) {
            mergedTaskId = String.valueOf(tid);
        }
        A2aJsonTraceLog.logAssembledDaToSa(agentName, mergedTaskId, merged);
        // Ensure terminal output reaches the SA tool column even when mid-flight
        // deltas were skipped (non-streaming onEvent path / empty incremental).
        // When onEvent was used, RemoteA2aStreamBridge.flushFinalOutput already
        // owns the correct call_id; skip the ambiguous process-wide bridge flush.
        if (onEvent == null) {
            JniRemoteToolColumn.flushFinalOutput(merged, agentName);
        }
        return merged;
    }

    private boolean handleNativeEvent(
            Map<String, Object> mapped,
            List<Map<String, Object>> rawEvents,
            Consumer<Map<String, Object>> onEvent,
            A2aTimingLog.Span timing,
            AtomicInteger eventCounter,
            AtomicBoolean firstEventLogged,
            String agentName) {
        A2aClientTaskSupport.extractTaskId(mapped).ifPresent(id -> activeTaskId = id);
        int eventIndex = eventCounter.incrementAndGet();
        if (firstEventLogged.compareAndSet(false, true)) {
            timing.mark("first_event", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventIndex", eventIndex,
                    "eventKind", A2aClientTaskSupport.describeMappedEventKind(mapped))));
        }
        rawEvents.add(mapped);
        Map<String, Object> transformed = A2ATransformer.fromA2aResponse(mapped);
        maybeLogSaReceivedDelta(agentName, activeTaskId, transformed);
        // When duplex onEvent is set (RemoteA2aStreamBridge / ability streaming),
        // mid-flight frames already reach the correct emitter+reply_id. Skip the
        // process-wide JniRemoteToolColumn forward so a late turn-1 frame cannot
        // land in turn-2's bridge slot under barge.
        if (onEvent != null) {
            onEvent.accept(transformed);
        } else {
            JniRemoteToolColumn.forwardWireEvent(mapped, agentName);
        }
        if (A2aClientTaskSupport.isTerminalClientEvent(mapped)) {
            timing.mark("terminal_event", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventIndex", eventIndex,
                    "eventKind", A2aClientTaskSupport.describeMappedEventKind(mapped))));
            return true;
        }
        // input-required is non-terminal in A2A, but for the caller it means "remote agent
        // suspended to ask the user" - release the blocking wait early so the prompt can be
        // surfaced to the user. The task stays in the remote TaskStore; a follow-up message
        // (same task id) resumes it. See OpenJiuwenA2aAgentExecutor.requiresInput emission.
        if (isInputRequiredEvent(mapped)) {
            timing.mark("input_required_release", A2aTimingLog.extra(Map.of(
                    "taskId", activeTaskId,
                    "eventIndex", eventIndex)));
            return true;
        }
        return false;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseEventMap(String json) {
        if (json == null || json.isBlank()) {
            return null;
        }
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            return parsed instanceof Map<?, ?> map ? (Map<String, Object>) map : null;
        } catch (Exception e) {
            LOG.warn("A2ARemoteClient: skip unparseable native event: {}", json);
            return null;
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

    private static String stringOrEmpty(Object value) {
        return value == null ? "" : String.valueOf(value);
    }

    /** Log user-visible mid-stream DA→SA chunks at SA receive time (Java-parity). */
    private static void maybeLogSaReceivedDelta(
            String agentName, String taskId, Map<String, Object> transformed) {
        if (transformed == null || transformed.isEmpty()) {
            return;
        }
        String text = extractDeltaText(transformed);
        if (text == null || text.isBlank()) {
            return;
        }
        A2aJsonTraceLog.logAssembledDaToSaDelta(agentName, taskId, transformed);
    }

    @SuppressWarnings("unchecked")
    private static String extractDeltaText(Map<String, Object> transformed) {
        Object output = transformed.get("output");
        if (output instanceof String s && !s.isBlank()) {
            return s.trim();
        }
        Object artifacts = transformed.get("artifacts");
        if (!(artifacts instanceof List<?> list) || list.isEmpty()) {
            return null;
        }
        StringBuilder sb = new StringBuilder();
        for (Object item : list) {
            if (!(item instanceof Map<?, ?> raw)) {
                continue;
            }
            Map<String, Object> art = (Map<String, Object>) raw;
            String fromParts = A2ATransformer.extractTextFromParts(art.get("parts"));
            if (fromParts != null && !fromParts.isBlank()) {
                if (sb.length() > 0) {
                    sb.append('\n');
                }
                sb.append(fromParts.trim());
            }
        }
        return sb.length() == 0 ? null : sb.toString();
    }

    static long resolveStreamingWaitTimeoutSeconds() {
        return DeferredA2aHandoffSettle.resolveDeferredHandoffTimeoutSeconds();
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
