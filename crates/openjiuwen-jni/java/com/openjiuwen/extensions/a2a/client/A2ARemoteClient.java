/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.jni.JniA2aClient;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;

/**
 * A2A remote client - slim Java shell over the Rust {@code LfA2aClient}
 * (a2a_client_lf, JSON-RPC over HTTP + SSE streaming) reached through
 * {@link JniA2aClient}.
 *
 * <p>This is the Rust-backed replacement for the old sdk-based
 * {@code A2ARemoteClient}. All A2A wire protocol - message/send, SSE event
 * stream, {@code *_chunk} artifact filtering, final-text merging - lives in
 * Rust; Java only forwards the inputs map and reads the merged
 * {@code {"output":"..."}} result.
 *
 * <p>Backend seam: {@code A2ACallTool} constructs {@code new
 * A2ARemoteClient(endpoint, card)} and calls
 * {@link #invokeStreaming(Map, Consumer)} regardless of backend. On the rust
 * core (this jar), it delegates to {@link JniA2aClient}. The agent-core-java
 * jar ships its own sdk-based {@code A2ARemoteClient} for the java backend;
 * that jar is untouched.
 *
 * <p>The {@code card} parameter is accepted for API parity but unused - the
 * Rust client only needs the {@code endpoint} URL (the JSON-RPC endpoint of
 * the remote agent, e.g. {@code http://host:port/a2a/jsonrpc/}).
 */
public class A2ARemoteClient {

    private static final Logger LOG = LoggerFactory.getLogger(A2ARemoteClient.class);

    private final String endpoint;
    private final Map<String, Object> card;

    public A2ARemoteClient(String endpoint) {
        this(endpoint, Map.of());
    }

    public A2ARemoteClient(String endpoint, Map<String, Object> card) {
        this.endpoint = endpoint;
        this.card = card != null ? new LinkedHashMap<>(card) : new LinkedHashMap<>();
    }

    public String getEndpoint() {
        return endpoint;
    }

    public Map<String, Object> getCard() {
        return Collections.unmodifiableMap(card);
    }

    /**
     * Send {@code inputs} ({@code {query, conversation_id}}) to the remote A2A
     * agent and return the merged result map (with an {@code "output"} key, or
     * an {@code "error"} key on failure).
     *
     * <p>The {@code onEvent} callback (when non-null) is invoked once with the
     * final merged map - the Rust client drives the SSE stream to completion
     * internally and returns only the merged final text, so there is no
     * per-chunk callback surface here.
     */
    public Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) {
        if (endpoint == null || endpoint.isBlank()) {
            Map<String, Object> err = new LinkedHashMap<>();
            err.put("error", "A2A endpoint is blank (card has no resolvable url)");
            return err;
        }
        JniA2aClient client = new JniA2aClient(endpoint);
        try {
            Map<String, Object> result = client.sendMessage(inputs, JniA2aClient.DEFAULT_TIMEOUT);
            if (onEvent != null && result != null) {
                onEvent.accept(result);
            }
            return result != null ? result : Map.of("output", "");
        } finally {
            try {
                client.destroy();
            } catch (Exception e) {
                LOG.debug("A2ARemoteClient: destroy ignored error: {}", e.toString());
            }
        }
    }

    /** Convenience: invoke without an event callback. */
    public Map<String, Object> invoke(Map<String, Object> inputs) {
        return invokeStreaming(inputs, null);
    }
}
