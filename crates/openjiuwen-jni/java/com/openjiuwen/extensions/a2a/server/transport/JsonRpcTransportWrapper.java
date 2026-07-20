/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.transport;

import com.google.gson.JsonSyntaxException;
import com.openjiuwen.extensions.a2a.common.A2aJsonTraceLog;
import com.openjiuwen.extensions.a2a.common.A2aTimingLog;
import com.openjiuwen.extensions.a2a.server.A2aServerConstants;
import org.a2aproject.sdk.common.A2AHeaders;
import org.a2aproject.sdk.grpc.utils.JSONRPCUtils;
import org.a2aproject.sdk.jsonrpc.common.json.IdJsonMappingException;
import org.a2aproject.sdk.jsonrpc.common.json.InvalidParamsJsonMappingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonMappingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.MethodNotFoundJsonMappingException;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AErrorResponse;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2ARequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AResponse;
import org.a2aproject.sdk.jsonrpc.common.wrappers.CancelTaskRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.CreateTaskPushNotificationConfigRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.DeleteTaskPushNotificationConfigRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.GetExtendedAgentCardRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.GetTaskPushNotificationConfigRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.GetTaskRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.ListTaskPushNotificationConfigsRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.ListTasksRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.NonStreamingJSONRPCRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.SendMessageRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.SendStreamingMessageRequest;
import org.a2aproject.sdk.jsonrpc.common.wrappers.SubscribeToTaskRequest;
import org.a2aproject.sdk.server.ServerCallContext;
import org.a2aproject.sdk.server.auth.UnauthenticatedUser;
import org.a2aproject.sdk.spec.A2AError;
import org.a2aproject.sdk.spec.AgentInterface;
import org.a2aproject.sdk.spec.InternalError;
import org.a2aproject.sdk.spec.InvalidParamsError;
import org.a2aproject.sdk.spec.InvalidRequestError;
import org.a2aproject.sdk.spec.JSONParseError;
import org.a2aproject.sdk.spec.MethodNotFoundError;
import org.a2aproject.sdk.spec.UnsupportedOperationError;
import org.a2aproject.sdk.transport.jsonrpc.context.JSONRPCContextKeys;
import org.a2aproject.sdk.transport.jsonrpc.handler.JSONRPCHandler;
import org.reactivestreams.FlowAdapters;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import reactor.core.publisher.Flux;

import java.time.Duration;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.concurrent.Flow;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;

/**
 * JSON-RPC transport wrapper for openJiuwen A2A server.
 */
public class JsonRpcTransportWrapper {

    private static final Logger LOG = LoggerFactory.getLogger(JsonRpcTransportWrapper.class);

    private final JSONRPCHandler jsonRpcHandler;

    public JsonRpcTransportWrapper(JSONRPCHandler jsonRpcHandler) {
        this.jsonRpcHandler = jsonRpcHandler;
    }

    public Object handleRequest(String body, Map<String, String> headers, Map<String, Object> metadata) {
        A2aJsonTraceLog.logServerRequest(body);
        long requestStartNanos = System.nanoTime();
        ServerCallContext context = buildServerCallContext(headers, metadata);
        try {
            A2ARequest<?> request = JSONRPCUtils.parseRequestBody(body, null);
            context.getState().put(JSONRPCContextKeys.METHOD_NAME_KEY, request.getMethod());
            boolean streaming = !(request instanceof NonStreamingJSONRPCRequest);
            context.getState().put(A2aServerConstants.ContextKeys.IS_STREAM_KEY, streaming);
            A2aTimingLog.logServerPhase(
                    null,
                    "request_received",
                    0L,
                    null,
                    A2aTimingLog.extra(Map.of("method", request.getMethod(), "streaming", streaming)));
            if (streaming) {
                LOG.info("Handling streaming A2A request");
                return handleStreamRequest(request, context, requestStartNanos);
            }
            LOG.info("Handling non-streaming A2A request");
            A2AResponse<?> response = processNonStreamingRequest((NonStreamingJSONRPCRequest<?>) request, context);
            A2aJsonTraceLog.logServerResponse(false, 0, response);
            A2aTimingLog.logServerPhase(
                    null,
                    "request_complete",
                    elapsedMs(requestStartNanos),
                    elapsedMs(requestStartNanos),
                    A2aTimingLog.extra(Map.of("method", request.getMethod(), "streaming", false)));
            return response;
        } catch (InvalidParamsJsonMappingException e) {
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(e.getId(), new InvalidParamsError(null, e.getMessage(), null));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        } catch (MethodNotFoundJsonMappingException e) {
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(e.getId(), new MethodNotFoundError(null, e.getMessage(), null));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        } catch (IdJsonMappingException e) {
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(e.getId(), new InvalidRequestError(null, e.getMessage(), null));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        } catch (JsonMappingException e) {
            A2AErrorResponse errorResponse =
                    new A2AErrorResponse(new InvalidRequestError(null, e.getMessage(), null));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        } catch (JsonSyntaxException | JsonProcessingException e) {
            A2AErrorResponse errorResponse = new A2AErrorResponse(new JSONParseError(e.getMessage()));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        } catch (Throwable t) {
            LOG.error("Handle JSON-RPC request error", t);
            A2AErrorResponse errorResponse = new A2AErrorResponse(new InternalError(t.getMessage()));
            A2aJsonTraceLog.logServerError(errorResponse);
            return errorResponse;
        }
    }

    private ServerCallContext buildServerCallContext(
            Map<String, String> headers, Map<String, Object> metadata) {
        Map<String, Object> state = new HashMap<>();
        state.put(JSONRPCContextKeys.HEADERS_KEY, headers);
        if (metadata != null) {
            state.putAll(metadata);
        }
        return new ServerCallContext(
                UnauthenticatedUser.INSTANCE,
                state,
                new HashSet<>(),
                resolveRequestedProtocolVersion(headers));
    }

    private static String resolveRequestedProtocolVersion(Map<String, String> headers) {
        if (headers != null) {
            for (Map.Entry<String, String> entry : headers.entrySet()) {
                if (A2AHeaders.A2A_VERSION.equalsIgnoreCase(entry.getKey())) {
                    String value = entry.getValue();
                    if (value != null && !value.isBlank()) {
                        return value;
                    }
                }
            }
        }
        // SDK 1.0 server only; avoid spec default of 0.3 when the header is absent.
        return AgentInterface.CURRENT_PROTOCOL_VERSION;
    }

    private Flux<? extends A2AResponse<?>> handleStreamRequest(
            A2ARequest<?> request, ServerCallContext context, long requestStartNanos) {
        try {
            Flow.Publisher<? extends A2AResponse<?>> publisher;
            if (request instanceof SendStreamingMessageRequest req) {
                publisher = jsonRpcHandler.onMessageSendStream(req, context);
            } else if (request instanceof SubscribeToTaskRequest req) {
                publisher = jsonRpcHandler.onSubscribeToTask(req, context);
            } else {
                return Flux.just(generateErrorResponse(request, new UnsupportedOperationError()));
            }
            AtomicInteger eventCounter = new AtomicInteger();
            AtomicBoolean firstEventLogged = new AtomicBoolean();
            AtomicLong firstEventNanos = new AtomicLong();
            return Flux.from(FlowAdapters.toPublisher(publisher))
                    .delaySubscription(Duration.ofMillis(10))
                    .index()
                    .doOnNext(tuple -> {
                        int eventIndex = tuple.getT1().intValue() + 1;
                        eventCounter.set(eventIndex);
                        if (firstEventLogged.compareAndSet(false, true)) {
                            firstEventNanos.set(System.nanoTime());
                            A2aTimingLog.logServerPhase(
                                    null,
                                    "stream_first_event",
                                    elapsedMs(requestStartNanos),
                                    elapsedMs(requestStartNanos),
                                    A2aTimingLog.extra(Map.of(
                                            "method", request.getMethod(),
                                            "eventIndex", eventIndex)));
                        }
                        A2aJsonTraceLog.logServerResponse(true, eventIndex, tuple.getT2());
                    })
                    .doOnComplete(() -> A2aTimingLog.logServerPhase(
                            null,
                            "stream_complete",
                            elapsedMs(requestStartNanos),
                            firstEventLogged.get()
                                    ? elapsedMs(firstEventNanos.get())
                                    : elapsedMs(requestStartNanos),
                            A2aTimingLog.extra(Map.of(
                                    "method", request.getMethod(),
                                    "eventCount", eventCounter.get()))))
                    .map(reactor.util.function.Tuple2::getT2);
        } catch (A2AError error) {
            return Flux.just(generateErrorResponse(request, error));
        }
    }

    private static long elapsedMs(long startNanos) {
        return (System.nanoTime() - startNanos) / 1_000_000L;
    }

    private A2AResponse<?> processNonStreamingRequest(
            NonStreamingJSONRPCRequest<?> request, ServerCallContext context) {
        if (request instanceof GetTaskRequest req) {
            return jsonRpcHandler.onGetTask(req, context);
        }
        if (request instanceof SendMessageRequest req) {
            return jsonRpcHandler.onMessageSend(req, context);
        }
        if (request instanceof CancelTaskRequest req) {
            return jsonRpcHandler.onCancelTask(req, context);
        }
        if (request instanceof GetTaskPushNotificationConfigRequest req) {
            return jsonRpcHandler.getPushNotificationConfig(req, context);
        }
        if (request instanceof CreateTaskPushNotificationConfigRequest req) {
            return jsonRpcHandler.setPushNotificationConfig(req, context);
        }
        if (request instanceof ListTaskPushNotificationConfigsRequest req) {
            return jsonRpcHandler.listPushNotificationConfigs(req, context);
        }
        if (request instanceof DeleteTaskPushNotificationConfigRequest req) {
            return jsonRpcHandler.deletePushNotificationConfig(req, context);
        }
        if (request instanceof ListTasksRequest req) {
            return jsonRpcHandler.onListTasks(req, context);
        }
        if (request instanceof GetExtendedAgentCardRequest req) {
            return jsonRpcHandler.onGetExtendedCardRequest(req, context);
        }
        return generateErrorResponse(request, new UnsupportedOperationError());
    }

    private A2AErrorResponse generateErrorResponse(A2ARequest<?> request, A2AError error) {
        return new A2AErrorResponse(request.getId(), error);
    }
}
