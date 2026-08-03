/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.transport;

import com.openjiuwen.extensions.a2a.common.A2aJsonTraceLog;
import com.openjiuwen.extensions.a2a.common.A2aTimingLog;
import com.openjiuwen.jni.JniA2aServer;
import com.google.gson.Gson;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AErrorResponse;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AResponse;
import org.a2aproject.sdk.spec.InternalError;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import reactor.core.publisher.Flux;
import reactor.core.scheduler.Schedulers;

import java.util.Map;

/**
 * JSON-RPC transport wrapper for the openJiuwen A2A server — **thin shell**.
 *
 * <p>The transport dispatch (method table → {@code RequestHandler} →
 * {@code JsonRpcResponse} / SSE stream-assembly) is sunk to Rust
 * ({@code openjiuwen_core::extension::a2a::dispatch::handle_jsonrpc_request}),
 * driven over JNI via {@link JniA2aServer#handleRequest(String, String, String)}.
 * This class keeps the host-facing contract the SDK {@code JsonRpcTransportWrapper}
 * had — {@link #handleRequest} returns an {@link A2AResponse} for unary methods
 * and a {@code Flux<A2AResponse>} for streaming methods — so the Spring
 * controller ({@code A2aJsonRpcController}) keeps serializing unary responses via
 * Jackson and streaming responses via {@code JsonUtil.toJson(response)} + SSE
 * framing unchanged.
 *
 * <p>Settle logic (answer/input_required/delegation_progress/...) lives in the
 * Rust {@code RustA2aExecutor} behind the cached {@code DefaultRequestHandler};
 * this shell only parses the wire envelope Rust returns
 * ({@code {"kind":"unary"|"stream"|"error", ...}}) and re-arms each
 * {@code JsonRpcResponse} as an SDK {@link A2AResponse} via
 * {@link A2aResponseAssembler} (the sealed-hierarchy entry point). The Rust
 * {@code JsonRpcResponse} JSON shape matches the SDK {@code A2AResponse} wire
 * shape, so the re-armed responses serialize back to the same per-event bytes.
 */
public class JsonRpcTransportWrapper {

    private static final Logger LOG = LoggerFactory.getLogger(JsonRpcTransportWrapper.class);

    private static final Gson GSON = new Gson();

    private final String agentId;

    public JsonRpcTransportWrapper(String agentId) {
        this.agentId = agentId;
    }

    /**
     * Dispatch a JSON-RPC request body to the Rust transport dispatch over JNI.
     *
     * @param body     the JSON-RPC request envelope
     * @param headers  the Spring request headers (passed to Rust as the
     *                 {@code ServiceParams} header multimap)
     * @param metadata reserved (ignored — the Rust dispatch derives context from
     *                  the body + headers, matching the SDK axum path)
     * @return an {@link A2AResponse} (unary), a {@code Flux<A2AResponse>}
     *         (streaming), or an {@link A2AErrorResponse} (internal error)
     */
    public Object handleRequest(String body, Map<String, String> headers, Map<String, Object> metadata) {
        A2aJsonTraceLog.logServerRequest(body);
        long requestStartNanos = System.nanoTime();
        String headersJson = headers == null ? "{}" : GSON.toJson(headers);
        String envelopeJson;
        try {
            envelopeJson = JniA2aServer.handleRequest(agentId, body, headersJson);
        } catch (Throwable t) {
            LOG.error("nativeHandleRequest threw", t);
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(new InternalError("JNI dispatch failed: " + t.getMessage()));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        }
        if (envelopeJson == null) {
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(new InternalError("nativeHandleRequest returned null"));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        }

        JsonObject envelope;
        try {
            envelope = JsonParser.parseString(envelopeJson).getAsJsonObject();
        } catch (RuntimeException e) {
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(new InternalError("invalid dispatch envelope: " + e.getMessage()));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        }

        String kind = envelope.has("kind") && envelope.get("kind").isJsonPrimitive()
                ? envelope.get("kind").getAsString() : null;

        if ("error".equals(kind)) {
            String message = envelope.has("message") && envelope.get("message").isJsonPrimitive()
                    ? envelope.get("message").getAsString() : "dispatch error";
            A2AErrorResponse errorResponse = new A2AErrorResponse(new InternalError(message));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        }

        if ("stream".equals(kind)) {
            long streamHandle = envelope.has("handle") && envelope.get("handle").isJsonPrimitive()
                    ? envelope.get("handle").getAsLong() : 0L;
            return pollStream(streamHandle, requestStartNanos);
        }

        // Default: unary. Rust returns the full JsonRpcResponse JSON under "response".
        A2AResponse<?> response = envelope.has("response") && envelope.get("response").isJsonObject()
                ? A2aResponseAssembler.toResponse(envelope.get("response").toString())
                : new A2AErrorResponse(new InternalError("missing response in unary envelope"));
        A2aJsonTraceLog.logServerResponse(false, 0, response);
        A2aTimingLog.logServerPhase(
                null,
                "request_complete",
                elapsedMs(requestStartNanos),
                elapsedMs(requestStartNanos),
                A2aTimingLog.extra(Map.of("streaming", false)));
        return response;
    }

    /**
     * Drive a Rust server-transport stream handle into a {@code Flux<A2AResponse>}
     * by polling {@link JniA2aServer#handleRequestPollEvent} until null
     * (stream ended / timeout), then {@link JniA2aServer#handleRequestStop}.
     *
     * <p>Each polled event is a serialized {@code JsonRpcResponse} JSON value
     * (the SSE {@code data:} payload) — re-armed as an SDK {@link A2AResponse}
     * via {@link A2aResponseAssembler} so the controller's
     * {@code JsonUtil.toJson(response)} produces the same wire bytes per event.
     */
    private Flux<A2AResponse<?>> pollStream(long streamHandle, long requestStartNanos) {
        if (streamHandle <= 0) {
            return Flux.just(new A2AErrorResponse(new InternalError("invalid stream handle")));
        }
        A2aTimingLog.logServerPhase(
                null,
                "request_received",
                0L,
                null,
                A2aTimingLog.extra(Map.of("streaming", true)));
        // Poll slice: long enough for a cold DA first-token (LLM often 30–60s),
        // but finite so cancel/stop stays responsive. Empty string = idle
        // timeout (retry); null = stream ended. See jni_a2a.rs Phase-3 note.
        final long pollSliceMs = 180_000L;
        // Blocking JNI poll must not run on the Netty/event-loop thread —
        // otherwise the first SSE write is deferred until the whole stream
        // finishes (client `sendStreamingStart` / message_sent ≈ stream_complete).
        return Flux.<A2AResponse<?>>create(sink -> {
                    while (!sink.isCancelled()) {
                        String eventJson;
                        try {
                            eventJson = JniA2aServer.handleRequestPollEvent(streamHandle, pollSliceMs);
                        } catch (Throwable t) {
                            LOG.error("nativeHandleRequestPollEvent threw", t);
                            sink.error(new RuntimeException("JNI poll failed", t));
                            break;
                        }
                        if (eventJson == null) {
                            break; // stream ended
                        }
                        if (eventJson.isEmpty()) {
                            continue; // idle timeout — keep waiting for next event
                        }
                        try {
                            sink.next(A2aResponseAssembler.toResponse(eventJson));
                        } catch (RuntimeException e) {
                            LOG.warn("Failed to re-arm stream event, skipping: {}", e.getMessage());
                        }
                    }
                    if (!sink.isCancelled()) {
                        sink.complete();
                    }
                })
                .subscribeOn(Schedulers.boundedElastic())
                .doOnCancel(() -> JniA2aServer.handleRequestStop(streamHandle))
                .doOnComplete(() -> {
                    JniA2aServer.handleRequestStop(streamHandle);
                    A2aTimingLog.logServerPhase(
                            null,
                            "stream_complete",
                            elapsedMs(requestStartNanos),
                            elapsedMs(requestStartNanos),
                            A2aTimingLog.extra(Map.of("streaming", true)));
                });
    }

    private static long elapsedMs(long startNanos) {
        return (System.nanoTime() - startNanos) / 1_000_000L;
    }
}
